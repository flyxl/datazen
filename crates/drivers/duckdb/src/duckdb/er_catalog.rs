//! Ordinary embedded DuckDB tables, exact physical catalog and schema only.
//! The legacy synthetic main/temp listing cannot authorize an ER snapshot.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

const MAX_TABLES:usize=256;
const MAX_ROWS:usize=65_536;
const MAX_LIST_BYTES:usize=128*1024;
const QUERY:&str=r#"
WITH selected AS (
  SELECT database_name, schema_name, table_name, table_oid
  FROM duckdb_tables()
  WHERE database_name = ? AND schema_name = ? AND NOT internal AND NOT temporary
       AND table_name IN ({names})
), source_constraints AS (
  SELECT k.*
  FROM selected s
  JOIN duckdb_constraints() k ON k.database_name=s.database_name AND k.schema_name=s.schema_name
       AND k.table_name=s.table_name AND k.table_oid=s.table_oid
  WHERE k.constraint_type IN ('PRIMARY KEY','FOREIGN KEY')
), resolved_targets AS (
  SELECT DISTINCT f.database_name, f.schema_name, f.table_oid, f.constraint_index,
         target.database_name AS target_catalog, target.schema_name AS target_schema,
         target.table_name AS target_table, key.constraint_column_names AS target_columns
  FROM source_constraints f
  JOIN duckdb_tables() target ON target.database_name=f.database_name
       AND target.schema_name=f.schema_name AND NOT target.internal AND NOT target.temporary
       AND translate(target.table_name,'ABCDEFGHIJKLMNOPQRSTUVWXYZ','abcdefghijklmnopqrstuvwxyz') =
           translate(f.referenced_table,'ABCDEFGHIJKLMNOPQRSTUVWXYZ','abcdefghijklmnopqrstuvwxyz')
  JOIN duckdb_constraints() key ON key.database_name=target.database_name
       AND key.schema_name=target.schema_name AND key.table_oid=target.table_oid
       AND key.constraint_type IN ('PRIMARY KEY','UNIQUE')
       AND list_transform(key.constraint_column_names, name ->
           translate(name,'ABCDEFGHIJKLMNOPQRSTUVWXYZ','abcdefghijklmnopqrstuvwxyz')) =
           list_transform(f.referenced_column_names, name ->
           translate(name,'ABCDEFGHIJKLMNOPQRSTUVWXYZ','abcdefghijklmnopqrstuvwxyz'))
  WHERE f.constraint_type='FOREIGN KEY'
), meta_rows AS (
  SELECT 1::BIGINT AS kind, c.table_name, c.column_index::BIGINT AS ordinal, c.column_name,
         c.data_type AS info, c.is_nullable AS nullable, NULL::VARCHAR AS left_columns,
         NULL::VARCHAR AS target_catalog, NULL::VARCHAR AS target_schema, NULL::VARCHAR AS target_table,
         NULL::VARCHAR AS right_columns
  FROM selected s
  JOIN duckdb_columns() c ON c.database_name=s.database_name AND c.schema_name=s.schema_name
       AND c.table_name=s.table_name AND c.table_oid=s.table_oid
  UNION ALL
  SELECT 2, k.table_name, k.constraint_index::BIGINT, NULL, NULL, NULL,
         CAST(to_json(k.constraint_column_names) AS VARCHAR),NULL,NULL,NULL,NULL
  FROM source_constraints k
  WHERE k.constraint_type='PRIMARY KEY'
  UNION ALL
  SELECT 3, k.table_name, k.constraint_index::BIGINT, NULL, k.referenced_table, NULL,
         CAST(to_json(k.constraint_column_names) AS VARCHAR),
         r.target_catalog,r.target_schema,r.target_table,
         CAST(to_json(r.target_columns) AS VARCHAR)
  FROM source_constraints k
  LEFT JOIN resolved_targets r ON r.database_name=k.database_name AND r.schema_name=k.schema_name
       AND r.table_oid=k.table_oid AND r.constraint_index=k.constraint_index
  WHERE k.constraint_type='FOREIGN KEY'
)
SELECT * FROM meta_rows ORDER BY kind,table_name,ordinal LIMIT 65537
"#;

fn scope_error()->DriverError {
    DriverError::Unsupported("DuckDB ER requires exact ordinary-table physical catalog and schema".into())
}
fn metadata_error()->DriverError {
    DriverError::QueryFailed("DuckDB ER catalog was incomplete or inconsistent".into())
}
fn valid(n:&str)->bool { !n.is_empty() && n.len()<=512 && !n.contains('\0') }
fn validate(db:&str,schema:Option<&str>,tables:&[String])->Result<(),DriverError>{
    if !valid(db) || schema.is_some_and(|name| !valid(name))
        || tables.is_empty() || tables.len()>MAX_TABLES
        || tables.iter().any(|n|!valid(n)) || tables.iter().collect::<BTreeSet<_>>().len()!=tables.len() {
        return Err(DriverError::InvalidConfig("Invalid or oversized DuckDB ER catalog request".into()));
    }
    // Legacy discovery reports synthetic namespaces without a physical
    // schema. Do not guess one; the neutral caller may use its legacy route.
    if schema.is_none() { return Err(scope_error()); }
    Ok(())
}
#[derive(Default)]
struct Table {
    columns:BTreeMap<i64,ErColumnMetadata>,
    pk:Option<Vec<String>>,
    fks:BTreeMap<i64,ErForeignKeyMetadata>,
}
fn names(raw:String)->Result<Vec<String>,DriverError>{
    if raw.len()>MAX_LIST_BYTES {return Err(metadata_error());}
    let fields:Vec<String>=serde_json::from_str(&raw).map_err(|_|metadata_error())?;
    if fields.is_empty() || fields.iter().any(|n|!valid(n))
        || fields.iter().collect::<BTreeSet<_>>().len()!=fields.len(){return Err(metadata_error());}
    Ok(fields)
}
fn driver_error(e: ::duckdb::Error)->DriverError{
    DriverError::QueryFailed(format!("DuckDB ER catalog read failed: {e}"))
}

fn collect(
    con:&mut ::duckdb::Connection, db:&str, schema:&str, tables:&[String],
)->Result<Vec<ErTableMetadata>,DriverError>{
    validate(db,Some(schema),tables)?;
    let sql=QUERY.replace("{names}",&vec!["?";tables.len()].join(","));
    let parameters=std::iter::once(db).chain(std::iter::once(schema)).chain(tables.iter().map(String::as_str));
    let mut selected:BTreeMap<_,_>=tables.iter().cloned().map(|t|(t,Table::default())).collect();
    // A single statement uses one DuckDB catalog transaction. The caller
    // holds the driver connection lock; no USE, ATTACH, DDL or session changes.
    let mut statement=con.prepare(&sql).map_err(driver_error)?;
    let mut rows=statement.query(::duckdb::params_from_iter(parameters)).map_err(driver_error)?;
    let mut length=0;
    while let Some(row)=rows.next().map_err(driver_error)?{
        length+=1;
        if length>MAX_ROWS{return Err(metadata_error());}
        let kind:i64=row.get(0).map_err(driver_error)?;
        let name:String=row.get(1).map_err(driver_error)?;
        let current=selected.get_mut(&name).ok_or_else(metadata_error)?;
        let ord:i64=row.get(2).map_err(driver_error)?;
        if ord<0{return Err(metadata_error());}
        match kind{
            1=>{
                let field=ErColumnMetadata { name:row.get(3).map_err(driver_error)?,
                    data_type:row.get(4).map_err(driver_error)?,
                    nullable:row.get(5).map_err(driver_error)?,is_primary_key:false };
                if !valid(&field.name)||field.data_type.is_empty()||current.columns.insert(ord,field).is_some(){
                    return Err(metadata_error());
                }
            }
            2=>{
                let k=names(row.get(6).map_err(driver_error)?)?;
                if current.pk.replace(k).is_some(){return Err(metadata_error());}
            }
            3=>{
                let raw_table:String=row.get(4).map_err(driver_error)?;
                let target=ErRelationIdentity {database:row.get(7).map_err(driver_error)?,
                    schema:Some(row.get(8).map_err(driver_error)?),table:row.get(9).map_err(driver_error)?};
                let columns=names(row.get(6).map_err(driver_error)?)?;
                let remote=names(row.get(10).map_err(driver_error)?)?;
                if !target.table.eq_ignore_ascii_case(&raw_table) || !valid(&target.table)||!valid(&target.database)
                    || !target.schema.as_deref().is_some_and(valid) || columns.len()!=remote.len()
                {return Err(metadata_error());}
                if current.fks.insert(ord,ErForeignKeyMetadata{target,columns,
                    target_columns:remote.into_iter().map(Some).collect()}).is_some(){
                    return Err(metadata_error());
                }
            }
            _=>return Err(metadata_error()),
        }
    }
    selected.into_iter().map(|(name,mut table)|{
        if table.columns.is_empty(){return Err(metadata_error());}
        let primary_keys=table.pk.unwrap_or_default();
        for column in table.columns.values_mut(){
            column.is_primary_key=primary_keys.contains(&column.name);
        }
        let found=table.columns.values().map(|c|c.name.as_str()).collect::<BTreeSet<_>>();
        if found.len()!=table.columns.len()||
            primary_keys.iter().chain(table.fks.values().flat_map(|f| &f.columns))
            .any(|field|!found.contains(field.as_str())){return Err(metadata_error());}
        Ok(ErTableMetadata {
            prediction: datazen_driver_api::ErPredictionMetadata::Unsupported,relation:ErRelationIdentity{database:db.into(),schema:Some(schema.into()),table:name},
            columns:table.columns.into_values().collect(),primary_keys,foreign_keys:table.fks.into_values().collect()})
    }).collect()
}

impl DuckDbDriver {
    pub(super) async fn read_physical_er_catalog(
        &self, handle:&ConnectionHandle, database:&str, schema:Option<&str>, tables:&[String],
    )->Result<Vec<ErTableMetadata>,DriverError>{
        validate(database,schema,tables)?;
        let database=database.to_owned();
        let schema=schema.ok_or_else(scope_error)?.to_owned();
        let tables=tables.to_vec();
        self.with_conn(handle,move |con|collect(con,&database,&schema,&tables)).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn actual_embedded_sql_preserves_columns_composite_pairs_and_physical_schema() {
        let mut conn=::duckdb::Connection::open_in_memory().unwrap();
        conn.execute_batch(r#"
          CREATE SCHEMA "schema.with.dot";
          CREATE SCHEMA other;
          CREATE TABLE "schema.with.dot"."same.name"(x INTEGER,y INTEGER, PRIMARY KEY (y,x));
          CREATE TABLE "schema.with.dot".child(b INTEGER,a INTEGER,
            FOREIGN KEY(a,b) REFERENCES "schema.with.dot"."same.name"(y,x));
          CREATE TABLE other.child(never_include VARCHAR);
          CREATE VIEW "schema.with.dot".only_view AS SELECT * FROM "schema.with.dot".child;
        "#).unwrap();
        let db:String=conn.query_row("SELECT current_database()",[],|row|row.get(0)).unwrap();
        let names=["same.name".into(),"child".into()];
        let rows=collect(&mut conn,&db,"schema.with.dot",&names).unwrap();
        assert_eq!(rows.iter().map(|t|t.relation.table.as_str()).collect::<Vec<_>>(),["child","same.name"]);
        assert_eq!(rows[0].columns.iter().map(|c|c.name.as_str()).collect::<Vec<_>>(),["b","a"]);
        assert_eq!(rows[1].primary_keys,["y","x"]);
        let fk=&rows[0].foreign_keys[0];
        assert_eq!(fk.target.database,db);
        assert_eq!(fk.target.schema.as_deref(),Some("schema.with.dot"));
        assert_eq!(fk.target.table,"same.name");
        assert_eq!(fk.columns,["a","b"]);
        assert_eq!(fk.target_columns,[Some("y".into()),Some("x".into())]);
        assert!(collect(&mut conn,&db,"schema.with.dot",&["only_view".into()]).is_err());
        assert!(collect(&mut conn,&db,"schema.with.dot",&["' OR 1=1 --".into()]).is_err());
        assert!(matches!(collect(&mut conn,"synthetic","schema.with.dot",&names), Err(DriverError::QueryFailed(_))));
    }

    #[test]
    fn only_absent_physical_schema_is_unsupported_after_input_validation() {
        let names = ["literal.table".into()];
        assert!(matches!(validate("catalog",None,&names), Err(DriverError::Unsupported(_))));
        assert!(validate("catalog",Some("schema.with.dot"),&names).is_ok());
        for result in [
            validate("",None,&names),
            validate("catalog",None,&[]),
            validate("catalog",None,&["a".into(),"a".into()]),
            validate("catalog",None,&vec!["x".into(); MAX_TABLES+1]),
            validate("catalog",Some(""),&names),
            validate("catalog",Some("invalid\0schema"),&names),
        ] {
            assert!(matches!(result, Err(DriverError::InvalidConfig(_))));
        }
    }

    #[test]
    fn ascii_identifier_matching_preserves_actual_spelling_without_unicode_fold() {
        let mut conn=::duckdb::Connection::open_in_memory().unwrap();
        conn.execute_batch(r#"
          CREATE SCHEMA "schema.with.dot";
          CREATE TABLE "schema.with.dot"."Ä.Target"("KeyMixed" INTEGER PRIMARY KEY);
          CREATE TABLE "schema.with.dot"."ä.Target"("KeyMixed" INTEGER PRIMARY KEY);
          CREATE TABLE "schema.with.dot".mixed("LocalMixed" INTEGER,
            FOREIGN KEY(localmixed) REFERENCES "schema.with.dot"."Ä.target"(keymixed));
        "#).unwrap();
        let db:String=conn.query_row("SELECT current_database()",[],|row|row.get(0)).unwrap();
        let rows=collect(&mut conn,&db,"schema.with.dot",&["mixed".into()]).unwrap();
        let fk=&rows[0].foreign_keys[0];
        assert_eq!(fk.target.table,"Ä.Target");
        assert_eq!(fk.columns,["LocalMixed"]);
        assert_eq!(fk.target_columns,[Some("KeyMixed".into())]);
    }
}
