//! Schema introspection (columns, table metadata).

#[path = "schema_table.rs"]
mod table;

use crate::postgres::PostgresDriver;
use crate::sql::{pg_regclass_name, resolve_pg_table_schema};
use datazen_driver_api::*;
use sqlx::Row;
use std::collections::HashMap;

/// Relation kinds that own columns (mirrors the table listing query).
const COLUMN_BEARING_RELKINDS: &str = "'r', 'v', 'm', 'f', 'p'";

fn relation_supports_consistent_snapshot(
    relkind: &str,
    is_partition: bool,
    participates_in_inheritance: bool,
) -> bool {
    relkind == "r" && !is_partition && !participates_in_inheritance
}

/// Fail loudly when `schema.table` does not resolve in the *current* database.
///
/// `information_schema.columns` is resolved against the session's active
/// database, so reading a table that lives in another catalog returns no rows.
/// That used to be reported as a successful, column-less table — which callers
/// then cached, hiding the mistake for the whole cache TTL. A relation that
/// genuinely exists but whose columns are privilege-filtered still resolves
/// here, so a real (if unusual) zero-column table keeps its old behavior.
async fn ensure_pg_relation_exists(
    connection: &mut sqlx::PgConnection,
    schema: Option<&str>,
    table: &str,
    display: &str,
) -> Result<(), DriverError> {
    let exists: Option<i32> = sqlx::query_scalar(&format!(
        "SELECT 1 FROM pg_catalog.pg_class c \
         JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace \
         WHERE c.relname = $1 AND c.relkind IN ({COLUMN_BEARING_RELKINDS}) \
           AND ($2::text IS NULL OR n.nspname = $2) \
         LIMIT 1"
    ))
    .bind(table)
    .bind(schema)
    .fetch_optional(&mut *connection)
    .await
    .map_err(|e| DriverError::QueryFailed(e.to_string()))?;

    if exists.is_some() {
        return Ok(());
    }

    // Not found under the requested schema. Report where the relation *does*
    // live, if anywhere: this distinguishes a mis-targeted read (the relation
    // is in another schema) from a genuinely absent table, without needing a
    // manual psql session against the same database.
    let elsewhere: Vec<String> = sqlx::query_scalar(&format!(
        "SELECT n.nspname FROM pg_catalog.pg_class c \
         JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace \
         WHERE c.relname = $1 AND c.relkind IN ({COLUMN_BEARING_RELKINDS}) \
         ORDER BY n.nspname"
    ))
    .bind(table)
    .fetch_all(&mut *connection)
    .await
    .unwrap_or_default();
    if !elsewhere.is_empty() {
        tracing::warn!(
            %table,
            requested_schema = ?schema,
            present_in = ?elsewhere,
            "relation exists, but not under the requested schema"
        );
    }

    let database: String = sqlx::query_scalar("SELECT current_database()")
        .fetch_one(&mut *connection)
        .await
        .unwrap_or_default();
    Err(DriverError::QueryFailed(format!(
        "Table '{display}' does not exist in the current database '{database}'"
    )))
}

/// PostgreSQL deliberately omits materialized views from
/// information_schema.columns. Read their actual projected fields with the
/// same namespace and visibility boundaries as the ordinary catalog path.
pub(super) async fn materialized_column_rows(
    connection: &mut sqlx::PgConnection,
    schema: Option<&str>,
    table: &str,
) -> Result<Vec<sqlx::postgres::PgRow>, DriverError> {
    sqlx::query(
        "SELECT a.attname::text AS column_name, \
                pg_catalog.format_type(a.atttypid, a.atttypmod) AS data_type, \
                pg_catalog.format_type(a.atttypid, a.atttypmod) AS migration_data_type, \
                CASE WHEN a.attnotnull THEN 'NO' ELSE 'YES' END AS is_nullable, \
                NULL::text AS column_default, 'NO'::text AS is_identity, \
                pg_catalog.col_description(c.oid, a.attnum) AS comment \
         FROM pg_catalog.pg_class c \
         JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace \
         JOIN pg_catalog.pg_attribute a ON a.attrelid = c.oid \
         WHERE c.relkind = 'm' AND c.relname::text = $1 \
           AND CASE WHEN $2::text IS NULL THEN pg_catalog.pg_table_is_visible(c.oid) \
                    ELSE n.nspname::text = $2 END \
           AND pg_catalog.has_schema_privilege(n.oid, 'USAGE') \
           AND pg_catalog.has_column_privilege(c.oid, a.attnum, 'SELECT') \
           AND a.attnum > 0 AND NOT a.attisdropped ORDER BY a.attnum",
    )
    .bind(table)
    .bind(schema)
    .fetch_all(connection)
    .await
    .map_err(|error| DriverError::QueryFailed(error.to_string()))
}

impl PostgresDriver {
    pub(crate) async fn get_columns_impl(
        &self,
        handle: &ConnectionHandle,
        table: &str,
        database: &str,
        schema: Option<&str>,
    ) -> Result<(Vec<ColumnSchema>, Vec<String>), DriverError> {
        validate_schema_target(self, database, schema, SchemaScope::ExactSchema)?;
        let (schema, bare_table) = resolve_pg_table_schema(table, schema);
        let mut connection = crate::session_connection::for_session(self, handle, database).await?;
        let regclass = pg_regclass_name(schema, bare_table);

        let mut cols = sqlx::query(
            r#"
                    SELECT column_name, data_type, is_nullable, column_default, is_identity,
                           col_description((quote_ident(table_schema)||'.'||quote_ident(table_name))::regclass, ordinal_position) as comment
                    FROM information_schema.columns
                    WHERE table_name = $1
                      AND ($2::text IS NULL OR table_schema = $2)
                    ORDER BY ordinal_position
                    "#,
        )
        .bind(bare_table)
        .bind(schema)
        .fetch_all(&mut *connection)
        .await
        .map_err(|e| DriverError::QueryFailed(e.to_string()))?;

        if cols.is_empty() {
            cols = materialized_column_rows(&mut connection, schema, bare_table).await?;
        }

        // No columns for a relation that does not exist here: the caller asked
        // for a table of another database (or a dropped one). Report it instead
        // of handing out an empty column list.
        if cols.is_empty() {
            ensure_pg_relation_exists(&mut connection, schema, bare_table, table).await?;
        }

        // `quote_ident($1)::regclass` fails when the table is not on search_path.
        // Columns must still load so SQL autocomplete can list fields.
        let pk_rows = sqlx::query(
            r#"
                    SELECT a.attname
                    FROM pg_index i
                    JOIN LATERAL unnest(i.indkey) WITH ORDINALITY AS k(attnum, position)
                        ON k.position <= COALESCE((to_jsonb(i)->>'indnkeyatts')::integer, i.indnatts)
                    JOIN pg_attribute a ON a.attrelid = i.indrelid AND a.attnum = k.attnum
                    WHERE i.indrelid = $1::regclass AND i.indisprimary
                    ORDER BY k.position
                    "#,
        )
        .bind(&regclass)
        .fetch_all(&mut *connection)
        .await
        .unwrap_or_default();

        let pk_names: Vec<String> = pk_rows.iter().map(|r| r.get::<String, _>(0)).collect();
        let columns: Vec<ColumnSchema> = cols
            .iter()
            .map(|r| {
                let name: String = r.get("column_name");
                let nullable: String = r.get("is_nullable");
                ColumnSchema {
                    is_primary_key: pk_names.contains(&name),
                    name,
                    data_type: r.get("data_type"),
                    nullable: nullable == "YES",
                    default_value: r.get("column_default"),
                    comment: r.get("comment"),
                    is_auto_increment: r.get::<String, _>("is_identity") == "YES"
                        || r.get::<Option<String>, _>("column_default")
                            .as_deref()
                            .is_some_and(|default| default.contains("nextval(")),
                }
            })
            .collect();

        Ok((columns, pk_names))
    }

    pub(crate) async fn get_table_schema_impl(
        &self,
        handle: &ConnectionHandle,
        table: &str,
        database: &str,
        schema: Option<&str>,
    ) -> Result<TableSchema, DriverError> {
        validate_schema_target(self, database, schema, SchemaScope::ExactSchema)?;
        let mut connection = crate::session_connection::for_session(self, handle, database).await?;
        self.table_schema_exact_on_connection(&mut connection, table, schema)
            .await
    }

    pub(crate) async fn get_all_columns_impl(
        &self,
        handle: &ConnectionHandle,
        database: &str,
        schema: Option<&str>,
    ) -> Result<HashMap<String, (Vec<ColumnSchema>, Vec<String>)>, DriverError> {
        validate_schema_target(self, database, schema, SchemaScope::AnySchema)?;
        let mut connection = crate::session_connection::for_session(self, handle, database).await?;
        let schema_ref = schema.map(str::trim).filter(|s| !s.is_empty());

        // `$1 IS NULL` means "every user schema", matching `get_tables` so the
        // ER diagram and the table list always describe the same set.
        let rows = sqlx::query(
            r#"
            SELECT
                c.table_schema,
                c.table_name,
                c.column_name,
                c.data_type,
                c.is_nullable,
                c.column_default,
                col_description(
                    (quote_ident(c.table_schema)||'.'||quote_ident(c.table_name))::regclass,
                    c.ordinal_position
                ) AS comment,
                CASE WHEN pk.column_name IS NOT NULL THEN true ELSE false END AS is_primary_key
            FROM information_schema.columns c
            LEFT JOIN (
                SELECT ku.table_schema, ku.table_name, ku.column_name
                FROM information_schema.table_constraints tc
                JOIN information_schema.key_column_usage ku
                  ON ku.constraint_name = tc.constraint_name
                 AND ku.table_schema = tc.table_schema
                WHERE tc.constraint_type = 'PRIMARY KEY'
            ) pk ON c.table_schema = pk.table_schema
                AND c.table_name = pk.table_name
                AND c.column_name = pk.column_name
            WHERE ($1::text IS NULL OR c.table_schema = $1)
              AND c.table_schema NOT IN ('pg_catalog', 'information_schema')
            ORDER BY c.table_schema, c.table_name, c.ordinal_position
            "#,
        )
        .bind(schema_ref)
        .fetch_all(&mut *connection)
        .await
        .map_err(|e| DriverError::QueryFailed(e.to_string()))?;

        let mut result: HashMap<String, (Vec<ColumnSchema>, Vec<String>)> = HashMap::new();
        let mut owners: HashMap<String, String> = HashMap::new();

        for row in &rows {
            let table_name: String = row.get("table_name");
            let table_schema: String = row.get("table_schema");
            let col_name: String = row.get("column_name");
            let nullable: String = row.get("is_nullable");
            let is_pk: bool = row.get("is_primary_key");

            let column = ColumnSchema {
                name: col_name.clone(),
                data_type: row.get("data_type"),
                nullable: nullable == "YES",
                default_value: row.get("column_default"),
                comment: row.get("comment"),
                is_primary_key: is_pk,
                is_auto_increment: false,
            };

            append_catalog_column(&mut result, &mut owners, table_name, table_schema, column);
        }

        Ok(result)
    }
}

/// Legacy batch output has bare-name keys: retain all columns of the first
/// owning schema, but never merge columns from another same-named relation.
fn append_catalog_column(
    result: &mut HashMap<String, (Vec<ColumnSchema>, Vec<String>)>,
    owners: &mut HashMap<String, String>,
    table: String,
    schema: String,
    column: ColumnSchema,
) {
    if let Some(owner) = owners.get(&table) {
        if owner != &schema {
            tracing::warn!(%table, kept = %owner, skipped = %schema,
                "get_all_columns: same-named table in another schema skipped");
            return;
        }
    } else {
        owners.insert(table.clone(), schema);
    }
    let entry = result.entry(table).or_default();
    if column.is_primary_key {
        entry.1.push(column.name.clone());
    }
    entry.0.push(column);
}

fn parse_pg_fk_deferrability(
    is_deferrable: &str,
    initially_deferred: &str,
) -> ForeignKeyDeferrability {
    if is_deferrable.eq_ignore_ascii_case("NO") {
        return ForeignKeyDeferrability::NotDeferrable;
    }

    if is_deferrable.eq_ignore_ascii_case("YES") {
        return if initially_deferred.eq_ignore_ascii_case("YES") {
            ForeignKeyDeferrability::DeferrableInitiallyDeferred
        } else if initially_deferred.eq_ignore_ascii_case("NO") {
            ForeignKeyDeferrability::DeferrableInitiallyImmediate
        } else {
            ForeignKeyDeferrability::Unknown
        };
    }

    ForeignKeyDeferrability::Unknown
}

fn qualified_pg_table_identity(schema: &str, table: &str) -> String {
    format!("{schema}.{table}")
}

/// Collapse a foreign key's column arrays down to their ordered distinct columns.
///
/// `information_schema` exposes the two sides of a foreign key as independent
/// aggregates, so a composite key is reported multiplied: a two-column key
/// arrives as `["pa", "pa", "pb", "pb"]` against `["a", "b", "a", "b"]`.
/// Consumers pair the arrays positionally, so that bloat silently becomes a
/// cartesian product — four predicates for a two-column key, i.e. a wrong JOIN.
///
/// Returns `None` when the sides cannot be reconciled (a different number of
/// distinct columns), letting the caller skip the constraint instead of
/// inventing a pairing.
pub(crate) fn normalise_fk_columns(
    columns: Vec<String>,
    referenced_columns: Vec<String>,
) -> Option<(Vec<String>, Vec<String>)> {
    use std::collections::HashSet;

    let distinct = |values: Vec<String>| -> Vec<String> {
        let mut seen: HashSet<String> = HashSet::new();
        values
            .into_iter()
            .filter(|value| seen.insert(value.clone()))
            .collect()
    };

    let from = distinct(columns);
    let to = distinct(referenced_columns);
    if from.is_empty() || from.len() != to.len() {
        return None;
    }
    Some((from, to))
}

fn parse_pg_check_definition(definition: &str) -> Option<String> {
    let expression = definition.trim().strip_prefix("CHECK ")?.trim();
    let expression = expression.strip_prefix('(')?.strip_suffix(')')?.trim();
    (!expression.is_empty()).then(|| expression.to_string())
}

#[cfg(test)]
mod schema_tests {
    use super::{
        append_catalog_column, normalise_fk_columns, parse_pg_check_definition,
        parse_pg_fk_deferrability, qualified_pg_table_identity,
        relation_supports_consistent_snapshot,
    };
    use datazen_driver_api::ForeignKeyDeferrability;

    #[test]
    fn batch_columns_preserve_composite_keys_and_same_schema_columns() {
        let mut result = std::collections::HashMap::new();
        let mut owners = std::collections::HashMap::new();
        for (schema, name, pk) in [
            ("public", "tenant_id", true),
            ("public", "id", true),
            ("public", "name", false),
            ("archive", "different", false),
            ("public", "created_at", false),
        ] {
            append_catalog_column(
                &mut result,
                &mut owners,
                "users".into(),
                schema.into(),
                datazen_driver_api::ColumnSchema {
                    name: name.into(),
                    data_type: "text".into(),
                    nullable: false,
                    default_value: None,
                    comment: None,
                    is_primary_key: pk,
                    is_auto_increment: false,
                },
            );
        }
        let (columns, keys) = &result["users"];
        assert_eq!(
            columns.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(),
            ["tenant_id", "id", "name", "created_at"]
        );
        assert_eq!(keys, &["tenant_id", "id"]);
    }

    fn owned(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_string()).collect()
    }

    #[test]
    fn postgres_foreign_key_identity_preserves_referenced_schema() {
        assert_eq!(
            qualified_pg_table_identity("archive", "events"),
            "archive.events"
        );
        assert_ne!(
            qualified_pg_table_identity("archive", "events"),
            qualified_pg_table_identity("public", "events")
        );
    }

    #[test]
    fn composite_key_is_collapsed_from_the_cartesian_bloat() {
        // What information_schema actually returns for (pa, pb) -> (a, b).
        let columns = owned(&["pa", "pa", "pb", "pb"]);
        let referenced = owned(&["a", "b", "a", "b"]);

        let (from, to) = normalise_fk_columns(columns, referenced).expect("reconcilable");

        assert_eq!(from, owned(&["pa", "pb"]));
        assert_eq!(to, owned(&["a", "b"]));
    }

    #[test]
    fn three_column_key_is_collapsed() {
        let columns = owned(&["c1", "c1", "c1", "c2", "c2", "c2", "c3", "c3", "c3"]);
        let referenced = owned(&["p1", "p2", "p3", "p1", "p2", "p3", "p1", "p2", "p3"]);

        let (from, to) = normalise_fk_columns(columns, referenced).expect("reconcilable");

        assert_eq!(from, owned(&["c1", "c2", "c3"]));
        assert_eq!(to, owned(&["p1", "p2", "p3"]));
    }

    #[test]
    fn single_column_key_is_unchanged() {
        let (from, to) =
            normalise_fk_columns(owned(&["customer_id"]), owned(&["id"])).expect("reconcilable");
        assert_eq!(from, owned(&["customer_id"]));
        assert_eq!(to, owned(&["id"]));
    }

    #[test]
    fn preserves_positional_order() {
        let (from, to) =
            normalise_fk_columns(owned(&["b", "a"]), owned(&["pb", "pa"])).expect("reconcilable");
        assert_eq!(from, owned(&["b", "a"]));
        assert_eq!(to, owned(&["pb", "pa"]));
    }

    #[test]
    fn only_local_postgres_table_relations_claim_snapshot_support() {
        assert!(relation_supports_consistent_snapshot("r", false, false));
        assert!(!relation_supports_consistent_snapshot("r", true, false));
        assert!(!relation_supports_consistent_snapshot("r", false, true));
        assert!(!relation_supports_consistent_snapshot("p", false, false));
        assert!(!relation_supports_consistent_snapshot("f", false, false));
        assert!(!relation_supports_consistent_snapshot("v", false, false));
        assert!(!relation_supports_consistent_snapshot("m", false, false));
    }

    #[test]
    fn unreconcilable_sides_are_rejected_rather_than_guessed() {
        assert!(normalise_fk_columns(owned(&["a", "b"]), owned(&["x"])).is_none());
        assert!(normalise_fk_columns(Vec::new(), Vec::new()).is_none());
    }

    #[test]
    fn parses_postgres_check_definition_without_wrapper() {
        assert_eq!(
            parse_pg_check_definition("CHECK ((amount >= 0))").as_deref(),
            Some("(amount >= 0)")
        );
        assert!(parse_pg_check_definition("UNIQUE (id)").is_none());
    }

    #[test]
    fn parses_foreign_key_deferrability_from_catalog_values() {
        assert_eq!(
            parse_pg_fk_deferrability("NO", "NO"),
            ForeignKeyDeferrability::NotDeferrable
        );
        assert_eq!(
            parse_pg_fk_deferrability("YES", "NO"),
            ForeignKeyDeferrability::DeferrableInitiallyImmediate
        );
        assert_eq!(
            parse_pg_fk_deferrability("YES", "YES"),
            ForeignKeyDeferrability::DeferrableInitiallyDeferred
        );
        assert_eq!(
            parse_pg_fk_deferrability("YES", "unknown"),
            ForeignKeyDeferrability::Unknown
        );
    }
}
