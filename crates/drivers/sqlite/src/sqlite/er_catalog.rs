//! Read the metadata an ER diagram needs, without migration blockers or DDL.
use super::SqliteDriver;
use datazen_driver_api::{
    validate_schema_target, ConnectionHandle, DriverError, ErColumnMetadata, ErForeignKeyMetadata,
    ErPredictionIndex, ErPredictionMetadata, ErRelationIdentity, ErTableMetadata, SchemaScope,
};
use futures_util::TryStreamExt;
use sqlx::{Row, SqliteConnection, SqlitePool};
use std::collections::{BTreeMap, BTreeSet};

const MAX_TABLES: usize = 512;
const MAX_FK_PAIRS: usize = 131_072;
const MAX_COLUMNS: usize = 1_048_576;

fn invalid_request() -> DriverError {
    DriverError::InvalidConfig("Invalid or oversized SQLite ER catalog request".into())
}

fn unavailable() -> DriverError {
    DriverError::QueryFailed("Could not read the complete SQLite ER catalog".into())
}

pub(super) async fn read(
    driver: &SqliteDriver,
    handle: &ConnectionHandle,
    database: &str,
    schema: Option<&str>,
    tables: &[String],
) -> Result<Vec<ErTableMetadata>, DriverError> {
    validate_schema_target(driver, database, schema, SchemaScope::ExactSchema)
        .map_err(|_| invalid_request())?;
    // Unlike older Structure reads, never treat a path/blank database as main.
    if database.is_empty() || database.contains('\0')
        || database != SqliteDriver::effective_database(database)
    {
        return Err(invalid_request());
    }
    let pools = driver.pools.read().await;
    let pool = SqliteDriver::get_pool(&pools, handle)?;
    read_pool(pool, database, tables).await
}

async fn read_pool(
    pool: &SqlitePool,
    database: &str,
    tables: &[String],
) -> Result<Vec<ErTableMetadata>, DriverError> {
    let names = requested(tables)?;
    if names.is_empty() {
        return Ok(Vec::new());
    }
    // Batched reads on one connection and transaction: all result
    // sets see the same schema snapshot. The job caller owns/rechecks the
    // session and namespace; no query opens or attaches a database.
    let mut tx = pool.begin().await.map_err(|_| unavailable())?;
    let result = read_connection(&mut tx, database, names).await?;
    tx.commit().await.map_err(|_| unavailable())?;
    Ok(result)
}

fn requested(tables: &[String]) -> Result<BTreeSet<&str>, DriverError> {
    if tables.len() > MAX_TABLES {
        return Err(invalid_request());
    }
    let mut names = BTreeSet::new();
    for name in tables {
        if name.is_empty() || name.len() > 1024 || name.contains('\0')
            || name.get(..7).is_some_and(|prefix| prefix.eq_ignore_ascii_case("sqlite_"))
            || !names.insert(name.as_str())
        {
            return Err(invalid_request());
        }
    }
    Ok(names)
}

#[derive(Default)]
struct TableRows {
    columns: Vec<ErColumnMetadata>,
    key_order: BTreeMap<i64, String>,
    foreign_keys: BTreeMap<i64, ErForeignKeyMetadata>,
    last_cid: Option<i64>,
    incomplete: bool,
    indexes: BTreeMap<String, ErPredictionIndex>,
}

async fn read_connection(
    conn: &mut SqliteConnection,
    database: &str,
    names: BTreeSet<&str>,
) -> Result<Vec<ErTableMetadata>, DriverError> {
    let catalog = SqliteDriver::quote_schema(database);
    let binds = vec!["?"; names.len()].join(",");
    // sqlite_schema master names are BINARY identities. CROSS JOIN puts
    // that manifest before the parameterized virtual metadata table.
    let columns = format!(
        "SELECT t.name AS owner, p.cid, p.hidden, p.name, p.type, p.\"notnull\", p.pk \
         FROM {catalog}.sqlite_schema AS t CROSS JOIN pragma_table_xinfo(t.name, ?) AS p \
         WHERE t.type = 'table' AND t.name COLLATE BINARY IN ({binds}) \
         ORDER BY t.name COLLATE BINARY, p.cid"
    );
    let foreign_keys = format!(
        "SELECT t.name AS owner, p.id, p.seq, p.\"table\", p.\"from\", p.\"to\" \
         FROM {catalog}.sqlite_schema AS t CROSS JOIN pragma_foreign_key_list(t.name, ?) AS p \
         WHERE t.type = 'table' AND t.name COLLATE BINARY IN ({binds}) \
         ORDER BY t.name COLLATE BINARY, p.id, p.seq"
    );
    let mut result: BTreeMap<_, _> = names.iter().map(|&name| (name, TableRows::default())).collect();

    let mut query = sqlx::query(&columns).bind(database);
    for &name in &names {
        query = query.bind(name);
    }
    let mut rows = query.fetch(&mut *conn);
    let mut total = 0;
    while let Some(row) = rows.try_next().await.map_err(|_| unavailable())? {
        total += 1;
        if total > MAX_COLUMNS {
            return Err(unavailable());
        }
        let owner: &str = row.try_get("owner").map_err(|_| unavailable())?;
        let slot = result.get_mut(owner).ok_or_else(unavailable)?;
        if row.try_get::<i64, _>("hidden").map_err(|_| unavailable())? != 0 {
            slot.incomplete = true;
            continue;
        }
        let cid: i64 = row.try_get("cid").map_err(|_| unavailable())?;
        let key: i64 = row.try_get("pk").map_err(|_| unavailable())?;
        let name: String = row.try_get("name").map_err(|_| unavailable())?;
        let not_null: i64 = row.try_get("notnull").map_err(|_| unavailable())?;
        if cid < 0 || key < 0 || slot.last_cid.is_some_and(|last| cid <= last)
            || (key > 0 && slot.key_order.insert(key, name.clone()).is_some())
        {
            return Err(unavailable());
        }
        slot.last_cid = Some(cid);
        slot.columns.push(ErColumnMetadata {
            name,
            data_type: row.try_get("type").map_err(|_| unavailable())?,
            nullable: not_null == 0,
            is_primary_key: key > 0,
        });
    }
    drop(rows);
    if result.values().any(|slot| slot.columns.is_empty()) {
        // Missing, renamed, non-table, or unsupported projection: never
        // publish a shortened graph or guess a replacement namespace.
        return Err(unavailable());
    }

    let mut query = sqlx::query(&foreign_keys).bind(database);
    for &name in &names {
        query = query.bind(name);
    }
    let mut rows = query.fetch(&mut *conn);
    let mut total = 0;
    while let Some(row) = rows.try_next().await.map_err(|_| unavailable())? {
        total += 1;
        if total > MAX_FK_PAIRS {
            return Err(unavailable());
        }
        let owner: &str = row.try_get("owner").map_err(|_| unavailable())?;
        let slot = result.get_mut(owner).ok_or_else(unavailable)?;
        let id: i64 = row.try_get("id").map_err(|_| unavailable())?;
        let seq: usize = usize::try_from(row.try_get::<i64, _>("seq").map_err(|_| unavailable())?)
            .map_err(|_| unavailable())?;
        let target_table: String = row.try_get("table").map_err(|_| unavailable())?;
        let from: String = row.try_get("from").map_err(|_| unavailable())?;
        let to: Option<String> = row.try_get("to").map_err(|_| unavailable())?;
        if id < 0 {
            return Err(unavailable());
        }
        let relation = slot.foreign_keys.entry(id).or_insert_with(|| ErForeignKeyMetadata {
            target: ErRelationIdentity { database: database.into(), schema: None, table: target_table.clone() },
            columns: Vec::new(),
            target_columns: Vec::new(),
        });
        if relation.target.table != target_table || relation.columns.len() != seq {
            return Err(unavailable());
        }
        relation.columns.push(from);
        relation.target_columns.push(to);
    }
    drop(rows);
    // One batch on the same read snapshot. Exclude partial/expression indexes
    // as a whole: never turn part of an index into a false identity.
    let indexes = format!(r#"
        SELECT t.name AS owner, i.name AS idx, i."unique" AS uq, x.seqno, x.cid, x.name AS col
        FROM {catalog}.sqlite_schema AS t CROSS JOIN pragma_index_list(t.name, ?) AS i
        CROSS JOIN pragma_index_xinfo(i.name, ?) AS x
        WHERE t.type='table' AND t.name COLLATE BINARY IN ({binds}) AND i.partial=0 AND x.key=1
        ORDER BY t.name COLLATE BINARY, i.name COLLATE BINARY, x.seqno"#);
    let mut query = sqlx::query(&indexes).bind(database).bind(database);
    for &name in &names { query = query.bind(name); }
    let mut rows = query.fetch(&mut *conn);
    let mut excluded = BTreeSet::new();
    let mut count = 0;
    let complete = loop {
        let row = match rows.try_next().await {
            Ok(Some(row)) => row,
            Ok(None) => break true,
            Err(_) => break false,
        };
        count += 1;
        if count > MAX_COLUMNS { break false; }
        let owner: String = row.try_get("owner").map_err(|_| unavailable())?;
        let idx: String = row.try_get("idx").map_err(|_| unavailable())?;
        let col: Option<String> = row.try_get("col").map_err(|_| unavailable())?;
        let cid: i64 = row.try_get("cid").map_err(|_| unavailable())?;
        let slot = result.get_mut(owner.as_str()).ok_or_else(unavailable)?;
        let key = (owner, idx.clone());
        if cid < 0 || col.is_none() {
            slot.indexes.remove(&idx);
            excluded.insert(key);
            continue;
        }
        if excluded.contains(&key) { continue; }
        let unique = row.try_get::<i64, _>("uq").map_err(|_| unavailable())? != 0;
        let index = slot.indexes.entry(idx.clone()).or_insert_with(|| ErPredictionIndex { name: idx, unique, columns: Vec::new() });
        if row.try_get::<i64, _>("seqno").map_err(|_| unavailable())? != index.columns.len() as i64 { break false; }
        index.columns.extend(col);
    };
    drop(rows);
    Ok(result.into_iter().map(|(name, slot)| ErTableMetadata {
        prediction: if complete && !slot.incomplete { ErPredictionMetadata::Complete {
            indexes: slot.indexes.into_values().collect(),
        } } else { ErPredictionMetadata::Incomplete },
        relation: ErRelationIdentity { database: database.into(), schema: None, table: name.to_owned() },
        columns: slot.columns,
        primary_keys: slot.key_order.into_values().collect(),
        foreign_keys: slot.foreign_keys.into_values().collect(),
    }).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::sqlite::SqlitePoolOptions;

    #[tokio::test]
    async fn qualified_projection_preserves_composite_order_and_unknown_targets() {
        let pool = SqlitePoolOptions::new().max_connections(1)
            .connect("sqlite::memory:").await.unwrap();
        for statement in [
            r#"ATTACH DATABASE ':memory:' AS "side""#,
            r#"CREATE TABLE main."same" (wrong TEXT)"#,
            r#"CREATE TABLE "side"."same" (b TEXT, a INTEGER, derived INTEGER AS (a+1), PRIMARY KEY(a,b))"#,
            r#"CREATE TABLE "side"."資料表" (y TEXT, x INTEGER NOT NULL, FOREIGN KEY (x,y) REFERENCES "same"(a,b))"#,
            r#"CREATE TABLE "side"."implicit" (one INTEGER, two TEXT, FOREIGN KEY(one,two) REFERENCES "same")"#,
            r#"CREATE VIEW "side"."only_view" AS SELECT a FROM "same""#,
        ] {
            sqlx::query(statement).execute(&pool).await.unwrap();
        }
        let tables = ["資料表".into(), "same".into(), "implicit".into()];
        let graph = read_pool(&pool, "side", &tables).await.unwrap();
        assert_eq!(graph.iter().map(|t| t.relation.table.as_str()).collect::<Vec<_>>(),
            ["implicit", "same", "資料表"]);
        assert_eq!(graph[1].columns.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["b", "a"]);
        assert_eq!(graph[1].primary_keys, ["a", "b"]);
        assert_eq!(graph[2].foreign_keys[0].columns, ["x", "y"]);
        assert_eq!(graph[2].foreign_keys[0].target, graph[1].relation);
        assert_eq!(graph[1].relation.database, "side");
        assert_eq!(graph[1].relation.schema, None);
        assert_eq!(graph[2].foreign_keys[0].target_columns, [Some("a".into()), Some("b".into())]);
        assert_eq!(graph[0].foreign_keys[0].target_columns, [None, None]);
        assert!(!graph[2].columns[1].nullable);
        assert!(read_pool(&pool, "side", &["same".into(), "missing".into()]).await.is_err());
        assert!(read_pool(&pool, "side", &["only_view".into()]).await.is_err());
        assert!(read_pool(&pool, "side", &["Same".into()]).await.is_err());
        assert_eq!(read_pool(&pool, "main", &["same".into()]).await.unwrap()[0].columns[0].name, "wrong");
    }

    #[tokio::test]
    async fn complete_projection_does_not_trim_at_two_hundred() {
        let pool = SqlitePoolOptions::new().max_connections(1)
            .connect("sqlite::memory:").await.unwrap();
        let tables: Vec<_> = (0..257).map(|i| format!("t{i:03}")).collect();
        for (i, table) in tables.iter().enumerate() {
            let fk = i.checked_sub(1).map(|j| format!(", FOREIGN KEY(parent) REFERENCES t{j:03}(id)"))
                .unwrap_or_default();
            sqlx::query(&format!("CREATE TABLE {table} (id INTEGER PRIMARY KEY, parent INTEGER{fk})"))
                .execute(&pool).await.unwrap();
        }
        let result = read_pool(&pool, "main", &tables).await.unwrap();
        assert_eq!(result.iter().map(|t| t.relation.table.clone()).collect::<Vec<_>>(), tables);
        assert_eq!(result.iter().map(|t| t.foreign_keys.len()).sum::<usize>(), 256);
        assert!(read_pool(&pool, "main", &["t000".into(), "t000".into()]).await.is_err());
        assert!(read_pool(&pool, "main", &["sqlite_master".into()]).await.is_err());
    }
}
