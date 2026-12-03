//! Exact read-only-database ER catalog. SQL Server metadata is not versioned:
//! even high isolation requests are internally READ COMMITTED for catalog views.
//! Until writable DDL coherence is proven, do not return a purported snapshot
//! there. This path never switches databases, changes permissions or executes DDL.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

const MAX_TABLES: usize = 256;
const MAX_ROWS: usize = 65_536;
const SQL_PREFIX: &str = r#"
WITH admission AS (
  SELECT CAST(CASE
    WHEN DB_NAME() IS NULL OR NOT (DB_NAME() COLLATE Latin1_General_100_BIN2 = @P1 COLLATE Latin1_General_100_BIN2
      AND DATALENGTH(DB_NAME()) = DATALENGTH(@P1)) THEN -1
    WHEN USER_ID() IS NULL OR DATABASE_PRINCIPAL_ID(N'dbo') IS NULL
      OR USER_ID() <> DATABASE_PRINCIPAL_ID(N'dbo') THEN -2
    WHEN DATABASEPROPERTYEX(DB_NAME(), 'Updateability') = N'READ_ONLY' THEN 1
    WHEN DATABASEPROPERTYEX(DB_NAME(), 'Updateability') = N'READ_WRITE' THEN 0
    ELSE -3 END AS bigint) AS accepted
), selected AS (
  SELECT t.object_id, t.name
  FROM sys.tables t
  JOIN sys.schemas s ON s.schema_id = t.schema_id
  JOIN (VALUES {parameters}) AS req(name)
    ON t.name COLLATE Latin1_General_100_BIN2 = req.name COLLATE Latin1_General_100_BIN2
    AND DATALENGTH(t.name) = DATALENGTH(req.name)
  CROSS JOIN admission a
  WHERE a.accepted = 1 AND t.is_ms_shipped = 0
    AND s.name COLLATE Latin1_General_100_BIN2 = @P2 COLLATE Latin1_General_100_BIN2
    AND DATALENGTH(s.name) = DATALENGTH(@P2)
), relation_rows AS (
  SELECT CAST(0 AS bigint) kind, CAST(NULL AS nvarchar(128)) table_name,
         accepted ordinal, CAST(NULL AS nvarchar(128)) column_name,
         CAST(NULL AS nvarchar(512)) info, CAST(NULL AS bigint) extra1, CAST(NULL AS bigint) extra2,
         CAST(NULL AS nvarchar(128)) target_schema, CAST(NULL AS nvarchar(128)) target_table,
         CAST(NULL AS nvarchar(128)) target_column
  FROM admission
  UNION ALL
  SELECT 1, s.name, CAST(c.column_id AS bigint), c.name,
         CASE WHEN ty.is_user_defined = 1 THEN QUOTENAME(ts.name) + N'.' + QUOTENAME(ty.name)
              WHEN ty.name IN (N'nvarchar',N'nchar') THEN CONCAT(ty.name,N'(',CASE WHEN c.max_length = -1 THEN N'max' ELSE CONVERT(nvarchar(10),c.max_length/2) END,N')')
              WHEN ty.name IN (N'varchar',N'char',N'varbinary',N'binary') THEN CONCAT(ty.name,N'(',CASE WHEN c.max_length = -1 THEN N'max' ELSE CONVERT(nvarchar(10),c.max_length) END,N')')
              WHEN ty.name IN (N'decimal',N'numeric') THEN CONCAT(ty.name,N'(',c.precision,N',',c.scale,N')')
              WHEN ty.name IN (N'time',N'datetime2',N'datetimeoffset') THEN CONCAT(ty.name,N'(',c.scale,N')')
              ELSE ty.name END,
         CAST(c.is_nullable AS bigint), CAST(COALESCE(pk.key_ordinal,0) AS bigint), NULL,NULL,NULL
  FROM selected s
  JOIN sys.columns c ON c.object_id = s.object_id
  JOIN sys.types ty ON ty.user_type_id = c.user_type_id
  LEFT JOIN sys.schemas ts ON ts.schema_id = ty.schema_id
  LEFT JOIN (
    SELECT ic.object_id, ic.column_id, ic.key_ordinal
    FROM sys.indexes i
    JOIN sys.index_columns ic ON ic.object_id = i.object_id AND ic.index_id = i.index_id
    WHERE i.is_primary_key = 1 AND ic.key_ordinal > 0
  ) pk ON pk.object_id = c.object_id AND pk.column_id = c.column_id
  UNION ALL
  SELECT 2, s.name, CAST(fkc.constraint_column_id AS bigint), pc.name, NULL,
         CAST(fk.object_id AS bigint), CAST(fk.is_disabled AS bigint),
         rs.name, rt.name, rc.name
  FROM selected s
  JOIN sys.foreign_keys fk ON fk.parent_object_id = s.object_id
  LEFT JOIN sys.foreign_key_columns fkc ON fkc.constraint_object_id = fk.object_id
  LEFT JOIN sys.columns pc ON pc.object_id = fkc.parent_object_id AND pc.column_id = fkc.parent_column_id
  LEFT JOIN sys.tables rt ON rt.object_id = fk.referenced_object_id
  LEFT JOIN sys.schemas rs ON rs.schema_id = rt.schema_id
  LEFT JOIN sys.columns rc ON rc.object_id = fkc.referenced_object_id AND rc.column_id = fkc.referenced_column_id
)
SELECT TOP (65537) kind, table_name, ordinal, column_name, info, extra1, extra2,
       target_schema, target_table, target_column
FROM relation_rows ORDER BY kind, table_name, extra1, ordinal"#;

fn unavailable() -> DriverError {
    DriverError::Unsupported("SQL Server ER has no coherent catalog snapshot for writable databases".into())
}

fn incomplete() -> DriverError {
    DriverError::QueryFailed("SQL Server ER catalog was incomplete or inconsistent".into())
}

fn invalid_request() -> DriverError {
    DriverError::InvalidConfig("Invalid or oversized SQL Server ER catalog request".into())
}

fn valid_name(name: &str) -> bool {
    !name.is_empty() && name.encode_utf16().count() <= 128 && !name.contains('\0')
}

fn make_request(db: &str, schema: Option<&str>, tables: &[String])
    -> Result<(String, Vec<Value>), DriverError> {
    let schema = schema.filter(|s| valid_name(s)).ok_or_else(invalid_request)?;
    if !valid_name(db) || tables.is_empty() || tables.len() > MAX_TABLES
        || tables.iter().any(|s| !valid_name(s))
        || tables.iter().collect::<BTreeSet<_>>().len() != tables.len()
    { return Err(invalid_request()); }
    let params = (3..3 + tables.len()).map(|i| format!("(CAST(@P{i} AS nvarchar(128)))"))
        .collect::<Vec<_>>().join(",");
    let bound = std::iter::once(db).chain(std::iter::once(schema)).chain(tables.iter().map(String::as_str))
        .map(|s| Value::String(s.to_owned())).collect();
    Ok((SQL_PREFIX.replace("{parameters}", &params), bound))
}

fn integer(row: &[Option<Value>], i: usize) -> Result<i64, DriverError> {
    match row.get(i).and_then(Option::as_ref) {
        Some(Value::Integer(n)) => Ok(*n),
        _ => Err(incomplete()),
    }
}

fn text(row: &[Option<Value>], i: usize) -> Result<String, DriverError> {
    match row.get(i).and_then(Option::as_ref) {
        Some(Value::String(s)) if !s.is_empty() => Ok(s.clone()),
        _ => Err(incomplete()),
    }
}

#[derive(Default)]
struct Accumulator {
    columns: BTreeMap<i64, ErColumnMetadata>,
    pk: BTreeMap<i64, String>,
    fks: BTreeMap<i64, Foreign>,
}
struct Foreign {
    target: ErRelationIdentity,
    pairs: BTreeMap<i64, (String, String)>,
}

fn contiguous<T>(items: &BTreeMap<i64, T>) -> bool {
    items.keys().copied().eq(1..=items.len() as i64)
}

fn decode(rows: Vec<Vec<Option<Value>>>, db: &str, schema: &str, tables: &[String])
    -> Result<Vec<ErTableMetadata>, DriverError> {
    if rows.len() > MAX_ROWS { return Err(incomplete()); }
    let mut rows = rows.into_iter();
    let gate = rows.next().ok_or_else(incomplete)?;
    if integer(&gate,0)? != 0 { return Err(incomplete()); }
    match integer(&gate,2)? {
        1 => {}
        0 => return Err(unavailable()),
        _ => return Err(incomplete()),
    }
    let mut sources = tables.iter().cloned().map(|n| (n, Accumulator::default()))
        .collect::<BTreeMap<_,_>>();
    for row in rows {
        let table = text(&row,1)?;
        let item = sources.get_mut(&table).ok_or_else(incomplete)?;
        let ordinal = integer(&row,2)?;
        let name = text(&row,3)?;
        if ordinal <= 0 { return Err(incomplete()); }
        match integer(&row,0)? {
            1 => {
                let pk = integer(&row,6)?;
                let nullable = integer(&row,5)?;
                if pk < 0 || !(0..=1).contains(&nullable)
                    || pk > 0 && item.pk.insert(pk,name.clone()).is_some() {
                    return Err(incomplete());
                }
                if item.columns.insert(ordinal, ErColumnMetadata { name,
                    data_type:text(&row,4)?,nullable:nullable == 1,is_primary_key:pk > 0 }).is_some() {
                    return Err(incomplete());
                }
            }
            2 => {
                let identity = ErRelationIdentity {
                    database:db.to_owned(), schema:Some(text(&row,7)?), table:text(&row,8)?,
                };
                let key = integer(&row,5)?;
                if key <= 0 || !(0..=1).contains(&integer(&row,6)?) { return Err(incomplete()); }
                let fk = item.fks.entry(key).or_insert_with(|| Foreign {
                    target:identity.clone(), pairs:BTreeMap::new()
                });
                // Preserve catalog-declared constraints even if disabled (ER
                // observes declarations; it does not claim runtime enforcement).
                if fk.target != identity || fk.pairs.insert(ordinal,(name,text(&row,9)?)).is_some() {
                    return Err(incomplete());
                }
            }
            _ => return Err(incomplete()),
        }
    }
    sources.into_iter().map(|(table, source)| {
        if source.columns.is_empty() || !contiguous(&source.pk) { return Err(incomplete()); }
        let names: BTreeSet<_> = source.columns.values().map(|column| column.name.as_str()).collect();
        if names.len() != source.columns.len() { return Err(incomplete()); }
        let foreign_keys = source.fks.into_values().map(|fk| {
            if !contiguous(&fk.pairs) || !fk.pairs.values().all(|(n,_)| names.contains(n.as_str())) {
                return Err(incomplete());
            }
            let (columns,target_columns) = fk.pairs.into_values().map(|(a,b)|(a,Some(b))).unzip();
            Ok(ErForeignKeyMetadata { target:fk.target, columns,target_columns })
        }).collect::<Result<Vec<_>,DriverError>>()?;
        Ok(ErTableMetadata {
            prediction: datazen_driver_api::ErPredictionMetadata::Unsupported,
            relation:ErRelationIdentity { database:db.to_owned(),schema:Some(schema.to_owned()),table },
            columns:source.columns.into_values().collect(),primary_keys:source.pk.into_values().collect(),foreign_keys,
        })
    }).collect()
}

impl SqlServerDriver {
    pub(crate) async fn read_attached_er_catalog(
        &self, handle:&ConnectionHandle, database:&str, schema:Option<&str>, tables:&[String],
    ) -> Result<Vec<ErTableMetadata>, DriverError> {
        let (query, params) = make_request(database,schema,tables)?;
        let schema = schema.ok_or_else(invalid_request)?;
        let mut clients = self.clients.write().await;
        let client = clients.get_mut(&handle.pool_id)
            .ok_or_else(|| DriverError::ConnectionFailed("Connection pool not found".into()))?;
        let result = Self::run_with_params(client,&query,&params).await?;
        decode(result.rows,database,schema,tables)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    type Row = Vec<Option<Value>>;
    fn n(x:i64)->Option<Value> { Some(Value::Integer(x)) }
    fn s(x:&str)->Option<Value> { Some(Value::String(x.to_owned())) }
    fn gate(code:i64)->Row { vec![n(0),None,n(code),None,None,None,None,None,None,None] }
    fn col(order:i64,name:&str,primary:i64)->Row {
        vec![n(1),s("child"),n(order),s(name),s("int"),n(0),n(primary),None,None,None]
    }
    fn fk(order:i64,name:&str,target:&str)->Row {
        vec![n(2),s("child"),n(order),s(name),None,n(19),n(0),s("other.sch"),s("a.b"),s(target)]
    }

    #[test]
    fn scope_and_names_are_only_parameters_and_never_switch_session() {
        let table = "a.']--".to_owned();
        let (sql, vals) = make_request("d.]'",Some("a b"),&[table.clone()]).unwrap();
        assert!(sql.contains("VALUES (CAST(@P3 AS nvarchar(128)))"));
        assert!(!sql.contains(&table) && !sql.contains("d.]'") && !sql.contains("USE "));
        assert!(sql.contains("DATABASEPROPERTYEX") && sql.contains("USER_ID()"));
        assert_eq!(vals, vec![Value::String("d.]'".into()),Value::String("a b".into()),Value::String(table)]);
        assert!(make_request("db",None,&["a".into()]).is_err());
        assert!(make_request("db",Some("s"),&["a".into(),"a".into()]).is_err());
    }
    #[test]
    fn exact_composite_order_and_qualified_target_are_preserved() {
        let rows = vec![gate(1),col(3,"a",2),col(7,"b",1),fk(2,"b","y"),fk(1,"a","x")];
        let diagram=decode(rows,"db", "schema", &["child".into()]).unwrap();
        let child=&diagram[0];
        assert_eq!(child.relation.schema.as_deref(),Some("schema"));
        assert_eq!(child.primary_keys,["b","a"]);
        assert_eq!(child.columns.iter().map(|column|column.name.as_str()).collect::<Vec<_>>(),["a","b"]);
        let fk = &child.foreign_keys[0];
        assert_eq!(fk.columns,["a","b"]);
        assert_eq!(fk.target_columns,[Some("x".into()),Some("y".into())]);
        assert_eq!(fk.target.schema.as_deref(),Some("other.sch"));
        assert_eq!(fk.target.table,"a.b");
    }
    #[test]
    fn writable_denied_missing_or_partial_metadata_never_masquerades_as_empty() {
        let tables = ["child".into()];
        assert!(matches!(decode(vec![gate(0)],"db","s",&tables),Err(DriverError::Unsupported(_))));
        for denied in [-1, -2, -3] {
            assert!(matches!(decode(vec![gate(denied)],"db","s",&tables),Err(DriverError::QueryFailed(_))));
        }
        assert!(decode(vec![gate(1)],"db","s",&tables).is_err());
        assert!(decode(vec![gate(1),col(1,"a",1),fk(2,"a","x")],"db","s",&tables).is_err());
        assert!(decode(vec![gate(1),col(1,"a",1),fk(1,"unseen","x")],"db","s",&tables).is_err());
    }
}
