//! ChangeSet → parameterized DML + read-only preview SQL.

use datazen_driver_api::Value;
use serde::{Deserialize, Serialize};

use super::changeset::TableChangeSet;
use super::error::DataSyncError;
use super::model::{ChangeOperation, ConflictPolicy, RowChange};

/// Runtime-only identity-insert target for a generated SQL Server INSERT.
/// This is deliberately excluded from preview JSON; apply regenerates SQL
/// from the validated plan and attaches the trusted target metadata again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdentityInsertTarget {
    pub database: String,
    pub schema: Option<String>,
    pub table: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SqlStatement {
    pub table: String,
    pub operation: ChangeOperation,
    pub sql: String,
    pub preview_sql: String,
    pub parameters: Vec<Value>,
    pub row_key: Vec<Value>,
    #[serde(skip)]
    pub identity_insert: Option<IdentityInsertTarget>,
}

// Compatibility exports; implementation belongs to the driver SQL contract.
pub use datazen_driver_api::sql_identifiers::{
    qualify_relation_sql, qualify_table_sql, quote_ident_sql,
};

pub fn qualify_table_ident<Q>(schema: Option<&str>, table: &str, quote_ident: Q) -> String
where
    Q: Fn(&str) -> String,
{
    match schema.map(str::trim).filter(|s| !s.is_empty()) {
        Some(schema) => format!("{}.{}", quote_ident(schema), quote_ident(table)),
        None => quote_ident(table),
    }
}

/// `SELECT <all columns> … WHERE <pk> = <placeholder> … ORDER BY <pk> …` used by
/// the apply handler to verify one target row right before the batch writes it
/// (§5.3).
///
/// The predicate must **bind the reviewed key**: the target executor passes the
/// key values to `query_with_params` in the same order, and the handler reads
/// at most one row. A `pk IS NOT NULL` scan would instead answer with the
/// first row of the table, which silently verifies — and can accept — a row
/// the review never saw.
///
/// **An empty `pk_columns` is refused, not degraded.** There is no predicate to
/// bind and no key the handler could have read, so the only statement that
/// could be produced here is a full-table `SELECT` whose first row would be
/// taken for the reviewed row. Returning an error makes the missing key visible
/// at the boundary that owns it; the earlier "empty order clause" fallback
/// turned the same defect into a silently full-table scan.
///
/// 宿主边界 F4c-1 自桌面宿主下沉：SQL 与拒绝语义逐字保留。
pub fn select_by_key_sql(
    dialect: &dyn datazen_driver_api::SqlDialect,
    quote: &char,
    database: &str,
    schema: Option<&str>,
    table: &str,
    columns: &[String],
    pk_columns: &[String],
    column_types: &std::collections::HashMap<String, String>,
) -> Result<String, DataSyncError> {
    if pk_columns.is_empty() {
        return Err(DataSyncError::validation(format!(
            "target relation {database}.{table} has no primary key, so its reviewed row cannot be re-read before the write (§5.3)"
        )));
    }
    let mut parts = vec![database.to_string()];
    if let Some(schema) = schema {
        parts.push(schema.to_string());
    }
    parts.push(table.to_string());
    let qualified = parts
        .iter()
        .map(|part| quote_ident_sql(part, *quote))
        .collect::<Vec<_>>()
        .join(".");
    let projection = columns
        .iter()
        .map(|column| quote_ident_sql(column, *quote))
        .collect::<Vec<_>>()
        .join(", ");
    let predicate = pk_columns
        .iter()
        .enumerate()
        .map(|(offset, pk)| {
            // Placeholder indexes are 1-based and positional: the key values the
            // executor binds land in exactly this order.
            let placeholder = dialect
                .parameter_placeholder(offset + 1, column_types.get(pk).map(String::as_str))
                .map_err(|error| DataSyncError::validation(error.to_string()))?;
            Ok(format!("{} = {placeholder}", quote_ident_sql(pk, *quote)))
        })
        .collect::<Result<Vec<_>, DataSyncError>>()?
        .join(" AND ");
    let order = pk_columns
        .iter()
        .map(|pk| quote_ident_sql(pk, *quote))
        .collect::<Vec<_>>()
        .join(", ");
    Ok(format!(
        "SELECT {projection} FROM {qualified} WHERE {predicate} ORDER BY {order}"
    ))
}

pub fn mysql_placeholder(_index: usize) -> String {
    "?".into()
}

pub fn postgres_placeholder(index: usize) -> String {
    format!("${index}")
}

/// Optional PostgreSQL cast suffix for parameterized placeholders and preview literals.
pub fn postgres_type_cast(data_type: &str) -> Option<&'static str> {
    let t = data_type.trim().to_ascii_lowercase();
    if t == "uuid" {
        return Some("uuid");
    }
    if t.contains("timestamp with time zone") || t == "timestamptz" {
        return Some("timestamptz");
    }
    if t.contains("timestamp without time zone") || t == "timestamp" {
        return Some("timestamp");
    }
    if t == "date" {
        return Some("date");
    }
    if t == "numeric" || t.starts_with("numeric(") || t == "decimal" || t.starts_with("decimal(") {
        return Some("numeric");
    }
    if t == "time without time zone" || t == "time" {
        return Some("time");
    }
    if t == "jsonb" {
        return Some("jsonb");
    }
    if t == "json" {
        return Some("json");
    }
    None
}

pub fn postgres_typed_placeholder(index: usize, data_type: Option<&str>) -> String {
    match data_type.and_then(postgres_type_cast) {
        Some(cast) => format!("${index}::{cast}"),
        None => postgres_placeholder(index),
    }
}

fn column_type<'a>(
    column_names: &[String],
    column_types: &'a [String],
    col: &str,
) -> Option<&'a str> {
    column_names
        .iter()
        .position(|c| c == col)
        .and_then(|i| column_types.get(i).map(|s| s.as_str()))
}

fn binary_literal_placeholder(bytes: &[u8]) -> String {
    let hex = bytes
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    format!(
        "/* binary 0x{hex}; target driver literal required */ __DATAZEN_BINARY_LITERAL_REQUIRED__"
    )
}

pub fn format_literal(value: &Option<Value>) -> String {
    match value {
        None | Some(Value::Null) => "NULL".into(),
        Some(Value::Bool(true)) => "TRUE".into(),
        Some(Value::Bool(false)) => "FALSE".into(),
        Some(Value::Integer(n)) => n.to_string(),
        Some(Value::Float(n)) => n.to_string(),
        Some(Value::String(s)) => format!("'{}'", s.replace('\'', "''")),
        Some(Value::Bytes(bytes)) => binary_literal_placeholder(bytes),
        Some(Value::Timestamp(s)) => format!("'{}'", s.replace('\'', "''")),
        Some(Value::Json(j)) => format!("'{}'", j.to_string().replace('\'', "''")),
    }
}

pub fn format_typed_literal(value: &Option<Value>, data_type: Option<&str>) -> String {
    let lit = format_literal(value);
    if matches!(lit.as_str(), "NULL" | "TRUE" | "FALSE") {
        return lit;
    }
    match data_type.and_then(postgres_type_cast) {
        Some(cast) if lit.starts_with('\'') => format!("{lit}::{cast}"),
        _ => lit,
    }
}

pub fn generate_table_sql<Q, P>(
    table: &TableChangeSet,
    target_schema: Option<&str>,
    pk_columns: &[String],
    column_names: &[String],
    column_types: &[String],
    quote_ident: Q,
    placeholder: P,
) -> Result<Vec<SqlStatement>, DataSyncError>
where
    Q: Fn(&str) -> String + Copy,
    P: Fn(usize, Option<&str>) -> String,
{
    generate_table_sql_with_preview_formatter_and_policy(
        table,
        target_schema,
        pk_columns,
        column_names,
        column_types,
        quote_ident,
        placeholder,
        ConflictPolicy::Abort,
        |_, value, data_type| Ok(format_typed_literal(value, data_type)),
    )
}

pub fn generate_table_sql_with_preview_formatter<Q, P, L>(
    table: &TableChangeSet,
    target_schema: Option<&str>,
    pk_columns: &[String],
    column_names: &[String],
    column_types: &[String],
    quote_ident: Q,
    placeholder: P,
    preview_literal: L,
) -> Result<Vec<SqlStatement>, DataSyncError>
where
    Q: Fn(&str) -> String + Copy,
    P: Fn(usize, Option<&str>) -> String,
    L: Fn(&str, &Option<Value>, Option<&str>) -> Result<String, DataSyncError>,
{
    generate_table_sql_with_preview_formatter_and_policy(
        table,
        target_schema,
        pk_columns,
        column_names,
        column_types,
        quote_ident,
        placeholder,
        ConflictPolicy::Abort,
        preview_literal,
    )
}

/// Generate DML with an explicit optimistic-concurrency policy.
pub fn generate_table_sql_with_preview_formatter_and_policy<Q, P, L>(
    table: &TableChangeSet,
    target_schema: Option<&str>,
    pk_columns: &[String],
    column_names: &[String],
    column_types: &[String],
    quote_ident: Q,
    placeholder: P,
    conflict_policy: ConflictPolicy,
    preview_literal: L,
) -> Result<Vec<SqlStatement>, DataSyncError>
where
    Q: Fn(&str) -> String + Copy,
    P: Fn(usize, Option<&str>) -> String,
    L: Fn(&str, &Option<Value>, Option<&str>) -> Result<String, DataSyncError>,
{
    let qualified_table = qualify_table_ident(target_schema, &table.target_table, quote_ident);
    generate_table_sql_with_qualified_table_and_policy(
        table,
        &qualified_table,
        pk_columns,
        column_names,
        column_types,
        quote_ident,
        |index, data_type| Ok(placeholder(index, data_type)),
        conflict_policy,
        preview_literal,
    )
}

/// Generate a Data Sync ChangeSet using a relation string rendered by the
/// target driver adapter and fallible driver-owned parameter placeholders.
/// This is needed for dialects such as SQL Server, whose target reference may
/// include database, schema, and table parts and whose placeholder indexes
/// have a finite driver-defined range.
pub fn generate_table_sql_with_qualified_table_and_policy<Q, P, L>(
    table: &TableChangeSet,
    qualified_table: &str,
    pk_columns: &[String],
    column_names: &[String],
    column_types: &[String],
    quote_ident: Q,
    placeholder: P,
    conflict_policy: ConflictPolicy,
    preview_literal: L,
) -> Result<Vec<SqlStatement>, DataSyncError>
where
    Q: Fn(&str) -> String + Copy,
    P: Fn(usize, Option<&str>) -> Result<String, DataSyncError>,
    L: Fn(&str, &Option<Value>, Option<&str>) -> Result<String, DataSyncError>,
{
    if pk_columns.is_empty() {
        return Err(DataSyncError::validation(
            "cannot generate SQL without primary key columns",
        ));
    }
    let mut out = Vec::new();
    for change in &table.changes {
        out.push(statement_for_change(
            &table.target_table,
            qualified_table,
            change,
            pk_columns,
            column_names,
            column_types,
            &quote_ident,
            &placeholder,
            conflict_policy,
            &preview_literal,
        )?);
    }
    Ok(out)
}

fn statement_for_change<Q, P, L>(
    table: &str,
    qualified_table: &str,
    change: &RowChange,
    pk_columns: &[String],
    column_names: &[String],
    column_types: &[String],
    quote_ident: &Q,
    placeholder: &P,
    conflict_policy: ConflictPolicy,
    preview_literal: &L,
) -> Result<SqlStatement, DataSyncError>
where
    Q: Fn(&str) -> String,
    P: Fn(usize, Option<&str>) -> Result<String, DataSyncError>,
    L: Fn(&str, &Option<Value>, Option<&str>) -> Result<String, DataSyncError>,
{
    match change.operation {
        ChangeOperation::Insert => insert_sql(
            table,
            qualified_table,
            change,
            column_names,
            column_types,
            quote_ident,
            placeholder,
            preview_literal,
        ),
        ChangeOperation::Update => update_sql(
            table,
            qualified_table,
            change,
            pk_columns,
            column_names,
            column_types,
            quote_ident,
            placeholder,
            conflict_policy,
            preview_literal,
        ),
        ChangeOperation::Delete => delete_sql(
            table,
            qualified_table,
            change,
            pk_columns,
            column_names,
            column_types,
            quote_ident,
            placeholder,
            conflict_policy,
            preview_literal,
        ),
        ChangeOperation::Unchanged => Err(DataSyncError::validation(
            "unchanged rows must not generate SQL",
        )),
    }
}

fn insert_sql<Q, P, L>(
    table: &str,
    qualified_table: &str,
    change: &RowChange,
    column_names: &[String],
    column_types: &[String],
    quote_ident: &Q,
    placeholder: &P,
    preview_literal: &L,
) -> Result<SqlStatement, DataSyncError>
where
    Q: Fn(&str) -> String,
    P: Fn(usize, Option<&str>) -> Result<String, DataSyncError>,
    L: Fn(&str, &Option<Value>, Option<&str>) -> Result<String, DataSyncError>,
{
    let row = change
        .source_row
        .as_ref()
        .ok_or_else(|| DataSyncError::validation("INSERT requires a source row"))?;
    if row.len() != column_names.len() {
        return Err(DataSyncError::validation(
            "INSERT row width does not match column list",
        ));
    }
    let cols = column_names
        .iter()
        .map(|c| quote_ident(c))
        .collect::<Vec<_>>()
        .join(", ");
    let mut params = Vec::new();
    let mut preview_vals = Vec::new();
    let mut placeholders = Vec::new();
    for (i, cell) in row.iter().enumerate() {
        let col_type = column_types.get(i).map(|s| s.as_str());
        placeholders.push(placeholder(i + 1, col_type)?);
        params.push(cell.clone().unwrap_or(Value::Null));
        preview_vals.push(preview_literal(&column_names[i], cell, col_type)?);
    }
    Ok(SqlStatement {
        table: table.into(),
        operation: ChangeOperation::Insert,
        sql: format!(
            "INSERT INTO {qualified_table} ({cols}) VALUES ({})",
            placeholders.join(", ")
        ),
        preview_sql: format!(
            "INSERT INTO {qualified_table} ({cols}) VALUES ({})",
            preview_vals.join(", ")
        ),
        parameters: params,
        row_key: change.key.clone(),
        identity_insert: None,
    })
}

fn update_sql<Q, P, L>(
    table: &str,
    qualified_table: &str,
    change: &RowChange,
    pk_columns: &[String],
    column_names: &[String],
    column_types: &[String],
    quote_ident: &Q,
    placeholder: &P,
    conflict_policy: ConflictPolicy,
    preview_literal: &L,
) -> Result<SqlStatement, DataSyncError>
where
    Q: Fn(&str) -> String,
    P: Fn(usize, Option<&str>) -> Result<String, DataSyncError>,
    L: Fn(&str, &Option<Value>, Option<&str>) -> Result<String, DataSyncError>,
{
    let row = change
        .source_row
        .as_ref()
        .ok_or_else(|| DataSyncError::validation("UPDATE requires a source row"))?;
    if change.changed_columns.is_empty() {
        return Err(DataSyncError::validation(
            "UPDATE requires at least one changed column",
        ));
    }
    let mut params = Vec::new();
    let mut set_ph = Vec::new();
    let mut set_lit = Vec::new();
    let mut idx = 1usize;
    for col in &change.changed_columns {
        let pos = column_names.iter().position(|c| c == col).ok_or_else(|| {
            DataSyncError::validation(format!("changed column '{col}' is not in the column list"))
        })?;
        let cell = row.get(pos).cloned().flatten();
        let col_type = column_type(column_names, column_types, col);
        set_ph.push(format!(
            "{} = {}",
            quote_ident(col),
            placeholder(idx, col_type)?
        ));
        set_lit.push(format!(
            "{} = {}",
            quote_ident(col),
            preview_literal(col, &cell, col_type)?
        ));
        params.push(cell.unwrap_or(Value::Null));
        idx += 1;
    }
    let (where_ph, where_lit, where_params) = where_pk(
        pk_columns,
        &change.key,
        idx,
        column_names,
        column_types,
        quote_ident,
        placeholder,
        preview_literal,
    )?;
    let (expected_ph, expected_lit, expected_params) = if conflict_policy != ConflictPolicy::Force {
        let expected_start = idx + where_params.len();
        where_expected_target(
            pk_columns,
            change.target_row.as_ref(),
            expected_start,
            column_names,
            column_types,
            quote_ident,
            placeholder,
            preview_literal,
        )?
    } else {
        (String::new(), String::new(), Vec::new())
    };
    params.extend(where_params);
    params.extend(expected_params);
    let where_ph = join_where_clauses(&where_ph, &expected_ph);
    let where_lit = join_where_clauses(&where_lit, &expected_lit);
    Ok(SqlStatement {
        table: table.into(),
        operation: ChangeOperation::Update,
        sql: format!(
            "UPDATE {qualified_table} SET {} WHERE {}",
            set_ph.join(", "),
            where_ph
        ),
        preview_sql: format!(
            "UPDATE {qualified_table} SET {} WHERE {}",
            set_lit.join(", "),
            where_lit
        ),
        parameters: params,
        row_key: change.key.clone(),
        identity_insert: None,
    })
}

fn delete_sql<Q, P, L>(
    table: &str,
    qualified_table: &str,
    change: &RowChange,
    pk_columns: &[String],
    column_names: &[String],
    column_types: &[String],
    quote_ident: &Q,
    placeholder: &P,
    conflict_policy: ConflictPolicy,
    preview_literal: &L,
) -> Result<SqlStatement, DataSyncError>
where
    Q: Fn(&str) -> String,
    P: Fn(usize, Option<&str>) -> Result<String, DataSyncError>,
    L: Fn(&str, &Option<Value>, Option<&str>) -> Result<String, DataSyncError>,
{
    let target_row = change.target_row.as_ref();
    if conflict_policy != ConflictPolicy::Force {
        let target_row = target_row
            .ok_or_else(|| DataSyncError::validation("DELETE requires an expected target row"))?;
        if target_row.len() != column_names.len() {
            return Err(DataSyncError::validation(
                "DELETE target row width does not match column list",
            ));
        }
    }
    let (where_ph, where_lit, params) = where_pk(
        pk_columns,
        &change.key,
        1,
        column_names,
        column_types,
        quote_ident,
        placeholder,
        preview_literal,
    )?;
    let (expected_ph, expected_lit, expected_params) = if conflict_policy != ConflictPolicy::Force {
        let expected_start = 1 + params.len();
        where_expected_target(
            pk_columns,
            target_row,
            expected_start,
            column_names,
            column_types,
            quote_ident,
            placeholder,
            preview_literal,
        )?
    } else {
        (String::new(), String::new(), Vec::new())
    };
    let where_ph = join_where_clauses(&where_ph, &expected_ph);
    let where_lit = join_where_clauses(&where_lit, &expected_lit);
    let mut params = params;
    params.extend(expected_params);
    Ok(SqlStatement {
        table: table.into(),
        operation: ChangeOperation::Delete,
        sql: format!("DELETE FROM {qualified_table} WHERE {where_ph}"),
        preview_sql: format!("DELETE FROM {qualified_table} WHERE {where_lit}"),
        parameters: params,
        row_key: change.key.clone(),
        identity_insert: None,
    })
}

fn join_where_clauses(primary: &str, expected: &str) -> String {
    if expected.is_empty() {
        primary.to_string()
    } else if primary.is_empty() {
        expected.to_string()
    } else {
        format!("{primary} AND {expected}")
    }
}

/// Add optimistic-concurrency predicates for the target row captured during
/// comparison. Every non-PK column is checked with SQL NULL-safe equality.
/// The duplicated bound value is intentional: it keeps the expression
/// portable across PostgreSQL, MySQL and SQLite while never interpolating
/// target data into executable SQL.
fn where_expected_target<Q, P, L>(
    pk_columns: &[String],
    target_row: Option<&Vec<Option<Value>>>,
    start_index: usize,
    column_names: &[String],
    column_types: &[String],
    quote_ident: &Q,
    placeholder: &P,
    preview_literal: &L,
) -> Result<(String, String, Vec<Value>), DataSyncError>
where
    Q: Fn(&str) -> String,
    P: Fn(usize, Option<&str>) -> Result<String, DataSyncError>,
    L: Fn(&str, &Option<Value>, Option<&str>) -> Result<String, DataSyncError>,
{
    let target_row = target_row.ok_or_else(|| {
        DataSyncError::validation("UPDATE/DELETE requires an expected target row")
    })?;
    if target_row.len() != column_names.len() {
        return Err(DataSyncError::validation(
            "expected target row width does not match column list",
        ));
    }
    let mut ph = Vec::new();
    let mut lit = Vec::new();
    let mut params = Vec::new();
    let mut index = start_index;
    for (position, col) in column_names.iter().enumerate() {
        if pk_columns.iter().any(|pk| pk == col) {
            continue;
        }
        let ident = quote_ident(col);
        let expected = target_row[position].clone().unwrap_or(Value::Null);
        let expected_option = Some(expected.clone());
        let col_type = column_types.get(position).map(|s| s.as_str());
        let first = placeholder(index, col_type)?;
        let second = placeholder(index + 1, col_type)?;
        let first_lit = preview_literal(col, &expected_option, col_type)?;
        let second_lit = preview_literal(col, &expected_option, col_type)?;
        ph.push(format!(
            "({ident} = {first} OR ({ident} IS NULL AND {second} IS NULL))"
        ));
        lit.push(format!(
            "({ident} = {first_lit} OR ({ident} IS NULL AND {second_lit} IS NULL))"
        ));
        params.push(expected.clone());
        params.push(expected);
        index += 2;
    }
    Ok((ph.join(" AND "), lit.join(" AND "), params))
}

fn where_pk<Q, P, L>(
    pk_columns: &[String],
    key: &[Value],
    start_index: usize,
    column_names: &[String],
    column_types: &[String],
    quote_ident: &Q,
    placeholder: &P,
    preview_literal: &L,
) -> Result<(String, String, Vec<Value>), DataSyncError>
where
    Q: Fn(&str) -> String,
    P: Fn(usize, Option<&str>) -> Result<String, DataSyncError>,
    L: Fn(&str, &Option<Value>, Option<&str>) -> Result<String, DataSyncError>,
{
    if pk_columns.len() != key.len() {
        return Err(DataSyncError::validation(
            "primary key arity does not match row key",
        ));
    }
    let mut ph = Vec::new();
    let mut lit = Vec::new();
    let mut params = Vec::new();
    let mut index = start_index;
    for (col, value) in pk_columns.iter().zip(key.iter()) {
        let ident = quote_ident(col);
        match value {
            Value::Null => {
                ph.push(format!("{ident} IS NULL"));
                lit.push(format!("{ident} IS NULL"));
            }
            v => {
                let col_type = column_type(column_names, column_types, col);
                ph.push(format!("{} = {}", ident, placeholder(index, col_type)?));
                lit.push(format!(
                    "{} = {}",
                    ident,
                    preview_literal(col, &Some(v.clone()), col_type)?
                ));
                params.push(v.clone());
                index += 1;
            }
        }
    }
    Ok((ph.join(" AND "), lit.join(" AND "), params))
}

#[cfg(test)]
mod tests;
