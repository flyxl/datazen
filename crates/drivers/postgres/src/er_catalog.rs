//! Bounded, read-only PostgreSQL ER metadata. Unlike rich Structure metadata,
//! this never reads DDL, indexes, migration blockers or arbitrary user tables.
use crate::postgres::PostgresDriver;
use datazen_driver_api::{
    ConnectionHandle, DriverError, ErColumnMetadata, ErForeignKeyMetadata,
    ErRelationIdentity, ErTableMetadata,
};
use futures_util::TryStreamExt;
use sqlx::Row;
use std::collections::{BTreeMap, BTreeSet};

const SQL: &str = include_str!("er_catalog.sql");
const MAX_TABLES: usize = 512;
const MAX_FACTS: usize = 262_144;

fn invalid() -> DriverError {
    DriverError::InvalidConfig("Invalid or oversized PostgreSQL ER catalog request".into())
}

fn unavailable() -> DriverError {
    DriverError::QueryFailed("Could not read the complete PostgreSQL ER catalog".into())
}

fn valid_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= 1024 && !name.contains('\0')
}

fn requested<'a>(
    database: &str, schema: Option<&'a str>, tables: &'a [String],
) -> Result<(&'a str, BTreeSet<&'a str>), DriverError> {
    let schema = schema.filter(|s| valid_name(s)).ok_or_else(invalid)?;
    if !valid_name(database) || tables.len() > MAX_TABLES {
        return Err(invalid());
    }
    let mut names = BTreeSet::new();
    for name in tables {
        if !valid_name(name) || !names.insert(name.as_str()) { return Err(invalid()); }
    }
    Ok((schema, names))
}

#[derive(Default)]
struct Rows {
    columns: Vec<ErColumnMetadata>,
    primary: BTreeMap<i64, (i64, String)>,
    foreign: BTreeMap<i64, (i64, ErForeignKeyMetadata)>,
}

pub(crate) async fn read(
    driver: &PostgresDriver, handle: &ConnectionHandle, database: &str, schema: Option<&str>,
    tables: &[String],
) -> Result<Vec<ErTableMetadata>, DriverError> {
    let (schema, names) = requested(database, schema, tables)?;
    let mut connection = crate::session_connection::for_session(driver, handle, database)
        .await.map_err(|_| unavailable())?;
    // The same connection used for the statement is the independently bound
    // physical owner. The WHERE current_database() guard cannot silently
    // return rows from a different pool even on a same-name namespace.
    let mut facts = sqlx::query(SQL).bind(database).bind(schema).bind(tables)
        .fetch(&mut *connection);
    let mut tables = BTreeMap::<String, Rows>::new();
    let mut count = 0;
    let mut saw_namespace = false;
    while let Some(row) = facts.try_next().await.map_err(|_| unavailable())? {
        count += 1;
        if count > MAX_FACTS { return Err(unavailable()); }
        let kind: i32 = row.try_get("kind").map_err(|_| unavailable())?;
        if kind == -1 {
            if saw_namespace { return Err(unavailable()); }
            saw_namespace = true;
            continue;
        }
        let name: String = row.try_get("tab").map_err(|_| unavailable())?;
        if !names.contains(name.as_str()) { return Err(unavailable()); }
        let output = tables.entry(name).or_default();
        let part: i64 = row.try_get("part").map_err(|_| unavailable())?;
        let column: String = row.try_get("col").map_err(|_| unavailable())?;
        if part <= 0 || !valid_name(&column) { return Err(unavailable()); }
        match kind {
            0 => output.columns.push(ErColumnMetadata {
                name: column,
                data_type: row.try_get("data_type").map_err(|_| unavailable())?,
                nullable: row.try_get("nullable").map_err(|_| unavailable())?,
                is_primary_key: false,
            }),
            1 => {
                let constraint: i64 = row.try_get("constraint_oid").map_err(|_| unavailable())?;
                if output.primary.insert(part, (constraint, column)).is_some() {
                    return Err(unavailable());
                }
            }
            2 => {
                let oid: i64 = row.try_get("constraint_oid").map_err(|_| unavailable())?;
                let target = ErRelationIdentity {
                    database: database.into(),
                    schema: Some(row.try_get("target_schema").map_err(|_| unavailable())?),
                    table: row.try_get("target_table").map_err(|_| unavailable())?,
                };
                let target_column: String = row.try_get("target_col").map_err(|_| unavailable())?;
                if !valid_name(&target_column) { return Err(unavailable()); }
                let (last, entry) = output.foreign.entry(oid).or_insert_with(|| (0,
                    ErForeignKeyMetadata { target: target.clone(), columns: vec![], target_columns: vec![] }));
                if *last + 1 != part || entry.target != target { return Err(unavailable()); }
                *last = part;
                entry.columns.push(column);
                entry.target_columns.push(Some(target_column));
            }
            _ => return Err(unavailable()),
        }
    }
    // No partial success if a requested table vanished, lacks visibility, or
    // is outside the ordinary/partitioned table contract (e.g. a view).
    if !saw_namespace || tables.len() != names.len() { return Err(unavailable()); }
    tables.into_iter().map(|(name, mut rows)| {
        if rows.columns.is_empty() { return Err(unavailable()); }
        let pk_id = rows.primary.values().next().map(|(id, _)| *id);
        let mut primary_keys = Vec::with_capacity(rows.primary.len());
        for (ordinal, (id, column)) in rows.primary {
            if ordinal != primary_keys.len() as i64 + 1 || Some(id) != pk_id { return Err(unavailable()); }
            primary_keys.push(column);
        }
        let keys: BTreeSet<_> = primary_keys.iter().map(String::as_str).collect();
        for column in &mut rows.columns { column.is_primary_key = keys.contains(column.name.as_str()); }
        Ok(ErTableMetadata {
            prediction: datazen_driver_api::ErPredictionMetadata::Unsupported,
            relation: ErRelationIdentity { database: database.into(), schema: Some(schema.into()), table: name },
            columns: rows.columns,
            primary_keys,
            foreign_keys: rows.foreign.into_values().map(|(_, group)| group).collect(),
        })
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn request_validation_preserves_opaque_names_and_requires_namespace() {
        let names = vec!["a.b".into(), "quoted \"table\"".into()];
        let (namespace, tables) = requested("owned db", Some("schema.with.dot"), &names).unwrap();
        assert_eq!(namespace, "schema.with.dot");
        assert_eq!(tables, BTreeSet::from(["a.b", "quoted \"table\""]));
        assert!(requested("owned db", None, &names).is_err());
        assert!(requested("", Some("test"), &names).is_err());
        assert!(requested("owned db", Some("test"), &["same".into(), "same".into()]).is_err());
    }
}
