//! Keyset (seek) pagination SQL for same-family Data Sync compare.

use datazen_driver_api::Value;

use super::error::DataSyncError;
use super::sql::quote_ident_sql;

/// Build a parameterized `SELECT … ORDER BY pk LIMIT n` for keyset paging.
///
/// First page omits `WHERE`; subsequent pages use tuple comparison
/// `(pk1, pk2, …) > (placeholder…)` matching the PK `ORDER BY`.
pub fn build_keyset_select_sql<P>(
    table: &str,
    database: Option<&str>,
    schema: Option<&str>,
    family: &str,
    columns: &[String],
    pk_columns: &[String],
    after_key: Option<&[Value]>,
    limit: u32,
    quote: char,
    placeholder: P,
) -> Result<(String, Vec<Value>), DataSyncError>
where
    P: Fn(usize) -> Result<String, DataSyncError>,
{
    let key_idents = pk_columns
        .iter()
        .map(|c| quote_ident_sql(c, quote))
        .collect::<Vec<_>>();
    build_keyset_select_sql_with_order(
        table,
        database,
        schema,
        family,
        columns,
        pk_columns,
        &key_idents,
        after_key,
        limit,
        quote,
        placeholder,
    )
}

/// Build keyset SQL using driver-owned expressions for the key order.
///
/// The expressions are used in both the tuple seek predicate and `ORDER BY`.
/// This is what lets a driver make binary text ordering explicit when the
/// session's default collation is case-insensitive or otherwise unstable.
pub fn build_keyset_select_sql_with_order<P>(
    table: &str,
    database: Option<&str>,
    schema: Option<&str>,
    family: &str,
    columns: &[String],
    pk_columns: &[String],
    key_order_expressions: &[String],
    after_key: Option<&[Value]>,
    limit: u32,
    quote: char,
    placeholder: P,
) -> Result<(String, Vec<Value>), DataSyncError>
where
    P: Fn(usize) -> Result<String, DataSyncError>,
{
    build_keyset_select_sql_with_order_and_filter(
        table,
        database,
        schema,
        family,
        columns,
        pk_columns,
        key_order_expressions,
        after_key,
        limit,
        quote,
        placeholder,
        None,
    )
}

/// Build a keyset page with a driver-owned pagination clause and an additional
/// server-generated, parameterized predicate. The filter placeholders must
/// already use indexes after the seek-key placeholders, and its parameters are
/// appended after the seek key.
pub fn build_keyset_select_sql_with_order_and_filter<P>(
    table: &str,
    database: Option<&str>,
    schema: Option<&str>,
    family: &str,
    columns: &[String],
    pk_columns: &[String],
    key_order_expressions: &[String],
    after_key: Option<&[Value]>,
    limit: u32,
    quote: char,
    placeholder: P,
    filter: Option<(&str, &[Value])>,
) -> Result<(String, Vec<Value>), DataSyncError>
where
    P: Fn(usize) -> Result<String, DataSyncError>,
{
    let pagination_clause = format!("LIMIT {}", limit.max(1));
    build_keyset_select_sql_with_order_filter_and_pagination(
        table,
        database,
        schema,
        family,
        columns,
        pk_columns,
        key_order_expressions,
        after_key,
        &pagination_clause,
        quote,
        placeholder,
        filter,
    )
}

pub fn build_keyset_select_sql_with_order_filter_and_pagination<P>(
    table: &str,
    database: Option<&str>,
    schema: Option<&str>,
    family: &str,
    columns: &[String],
    pk_columns: &[String],
    key_order_expressions: &[String],
    after_key: Option<&[Value]>,
    pagination_clause: &str,
    quote: char,
    placeholder: P,
    filter: Option<(&str, &[Value])>,
) -> Result<(String, Vec<Value>), DataSyncError>
where
    P: Fn(usize) -> Result<String, DataSyncError>,
{
    build_keyset_select_sql_with_typed_seek(
        table,
        database,
        schema,
        family,
        columns,
        pk_columns,
        key_order_expressions,
        after_key,
        pagination_clause,
        quote,
        |index, _| placeholder(index),
        filter,
    )
}

/// The seek predicate owns the lexicographic parameter order, so its internal
/// callback also identifies the exact key column for each repeated binding.
pub(super) fn build_keyset_select_sql_with_typed_seek<P>(
    table: &str,
    database: Option<&str>,
    schema: Option<&str>,
    family: &str,
    columns: &[String],
    pk_columns: &[String],
    key_order_expressions: &[String],
    after_key: Option<&[Value]>,
    pagination_clause: &str,
    quote: char,
    placeholder: P,
    filter: Option<(&str, &[Value])>,
) -> Result<(String, Vec<Value>), DataSyncError>
where
    P: Fn(usize, usize) -> Result<String, DataSyncError>,
{
    if pk_columns.is_empty() {
        return Err(DataSyncError::validation(
            "keyset paging requires at least one primary key column",
        ));
    }
    if columns.is_empty() {
        return Err(DataSyncError::validation(
            "keyset paging requires at least one selected column",
        ));
    }
    if pagination_clause.trim().is_empty() {
        return Err(DataSyncError::validation(
            "keyset paging requires a pagination clause from the driver",
        ));
    }
    if key_order_expressions.len() != pk_columns.len() {
        return Err(DataSyncError::validation(
            "key order expression count does not match primary key columns",
        ));
    }
    if let Some(key) = after_key {
        if key.len() != pk_columns.len() {
            return Err(DataSyncError::validation(format!(
                "after_key length {} does not match pk column count {}",
                key.len(),
                pk_columns.len()
            )));
        }
    }

    let select_cols = columns
        .iter()
        .map(|c| quote_ident_sql(c, quote))
        .collect::<Vec<_>>()
        .join(", ");
    let order_cols = key_order_expressions
        .iter()
        .map(|c| format!("{c} ASC"))
        .collect::<Vec<_>>()
        .join(", ");

    let mut params = Vec::new();
    let mut where_clauses = Vec::new();
    if let Some(key) = after_key {
        // T-SQL has no row-value comparison syntax. Expand the seek into a
        // portable lexicographic disjunction, keeping every expression in the
        // same order used by ORDER BY. A placeholder is emitted for each
        // occurrence so both anonymous (`?`) and positional drivers can bind
        // the predicate without dialect-specific rewriting.
        let mut next_parameter = 1usize;
        let mut alternatives = Vec::with_capacity(key.len());
        for index in 0..key.len() {
            let mut terms = Vec::with_capacity(index + 1);
            for equal_index in 0..index {
                let ph = placeholder(next_parameter, equal_index)?;
                next_parameter += 1;
                terms.push(format!("{} = {ph}", key_order_expressions[equal_index]));
                params.push(key[equal_index].clone());
            }
            let ph = placeholder(next_parameter, index)?;
            next_parameter += 1;
            terms.push(format!("{} > {ph}", key_order_expressions[index]));
            params.push(key[index].clone());
            alternatives.push(format!("({})", terms.join(" AND ")));
        }
        where_clauses.push(if alternatives.len() == 1 {
            alternatives.remove(0)
        } else {
            format!("({})", alternatives.join(" OR "))
        });
    }
    if let Some((filter_sql, filter_params)) = filter {
        if filter_sql.trim().is_empty() {
            return Err(DataSyncError::validation("sync filter predicate is empty"));
        }
        let predicate = filter_sql
            .trim()
            .strip_prefix("WHERE ")
            .or_else(|| filter_sql.trim().strip_prefix("where "))
            .ok_or_else(|| {
                DataSyncError::validation("sync filter predicate must start with WHERE")
            })?;
        if predicate.trim().is_empty() {
            return Err(DataSyncError::validation("sync filter predicate is empty"));
        }
        where_clauses.push(format!("({predicate})"));
        params.extend_from_slice(filter_params);
    }
    let where_clause = if where_clauses.is_empty() {
        String::new()
    } else {
        format!(" WHERE {}", where_clauses.join(" AND "))
    };

    let qualified = super::sql::qualify_relation_sql(family, database, schema, table, quote);
    let sql = format!(
        "SELECT {select_cols} FROM {qualified}{where_clause} ORDER BY {order_cols} {pagination_clause}"
    );
    Ok((sql, params))
}

/// Number of bound seek parameters emitted for a composite key's portable
/// lexicographic predicate, or zero when there is no `after_key`.
pub fn keyset_seek_parameter_count(key_count: usize, has_after_key: bool) -> usize {
    if has_after_key {
        key_count.saturating_mul(key_count.saturating_add(1)) / 2
    } else {
        0
    }
}

#[cfg(test)]
mod tests;
