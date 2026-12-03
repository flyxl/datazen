//! Request-scoped, read-only projection of MySQL's transactional dictionary.
use super::MysqlDriver;
use datazen_driver_api::{
    ConnectionHandle, DriverError, ErColumnMetadata, ErForeignKeyMetadata, ErRelationIdentity,
    ErTableMetadata,
};
use futures_util::TryStreamExt;
use sqlx::{mysql::MySqlRow, Row};
use std::collections::{BTreeMap, BTreeSet};

const MAX_TABLES: usize = 512;
const MAX_ROWS: usize = 2_232_832;

// All names are values, never SQL identifiers. Explicit binary comparisons
// prevent an information_schema collation from merging distinct spellings.
// The columns and both sides of the constraint evidence come from ONE
// statement over MySQL 8+'s transactional dictionary views. Don't split this
// into separate autocommit reads or infer metadata from table/data reads.
const SQL: &str = r#"
WITH requested AS (
    SELECT wanted_name
    FROM JSON_TABLE(
        ?, '$[*]' COLUMNS (wanted_name VARCHAR(256) CHARACTER SET utf8mb4 PATH '$' ERROR ON EMPTY ERROR ON ERROR)
    ) AS manifest
),
principal_parts AS (
    SELECT CURRENT_USER() AS account_key, SUBSTRING_INDEX(CURRENT_USER(), '@', -1) AS host_part
),
principal_names AS (
    SELECT LEFT(account_key, CHAR_LENGTH(account_key) - CHAR_LENGTH(host_part) - 1) AS user_part, host_part
    FROM principal_parts
),
principal AS (
    -- If a grant-table quoting edge case is not representable here, deny
    -- rather than match a different account or try to reconstruct its grants.
    SELECT CAST(CONCAT(QUOTE(user_part), '@', QUOTE(host_part)) AS BINARY) AS grantee
    FROM principal_names
    WHERE LOCATE(CHAR(39), user_part) = 0 AND LOCATE(CHAR(92), user_part) = 0
      AND LOCATE(CHAR(39), host_part) = 0 AND LOCATE(CHAR(92), host_part) = 0
),
source_scope AS (
    SELECT t.TABLE_SCHEMA AS db_name, t.TABLE_NAME AS table_name
    FROM information_schema.TABLES AS t
    JOIN requested AS r ON CAST(CONVERT(t.TABLE_NAME USING utf8mb4) AS BINARY) = CAST(r.wanted_name AS BINARY)
    WHERE t.TABLE_SCHEMA = ?
      AND CAST(CONVERT(t.TABLE_SCHEMA USING utf8mb4) AS BINARY) = CAST(? AS BINARY)
      AND t.TABLE_TYPE = 'BASE TABLE'
),
key_rows AS (
    SELECT t.db_name, t.table_name, k.CONSTRAINT_NAME, k.ORDINAL_POSITION, k.COLUMN_NAME,
           k.REFERENCED_TABLE_SCHEMA, k.REFERENCED_TABLE_NAME, k.REFERENCED_COLUMN_NAME
    FROM source_scope AS t
    JOIN information_schema.KEY_COLUMN_USAGE AS k
      ON k.TABLE_SCHEMA = t.db_name AND k.TABLE_NAME = t.table_name
      AND CAST(k.TABLE_SCHEMA AS BINARY) = CAST(t.db_name AS BINARY)
      AND CAST(k.TABLE_NAME AS BINARY) = CAST(t.table_name AS BINARY)
      AND CAST(k.CONSTRAINT_SCHEMA AS BINARY) = CAST(t.db_name AS BINARY)
    WHERE CAST(k.CONSTRAINT_NAME AS BINARY) = CAST('PRIMARY' AS BINARY)
       OR k.REFERENCED_TABLE_NAME IS NOT NULL
),
candidate_scopes AS (
    SELECT CAST(db_name AS BINARY) AS db_key, CAST(table_name AS BINARY) AS table_key
    FROM source_scope
    UNION DISTINCT
    SELECT CAST(REFERENCED_TABLE_SCHEMA AS BINARY), CAST(REFERENCED_TABLE_NAME AS BINARY)
    FROM key_rows WHERE REFERENCED_TABLE_NAME IS NOT NULL
),
readable AS (
    -- A COLUMNS listing may omit trailing columns with column-only grants.
    -- Demand positive evidence of a direct table-wide/static SELECT grant.
    -- Scope grant checks literally; never expand/guess ACL wildcard rules.
    SELECT c.db_key, c.table_key
    FROM candidate_scopes AS c CROSS JOIN principal AS p
    WHERE EXISTS (
        SELECT 1 FROM information_schema.TABLE_PRIVILEGES AS g
        WHERE CAST(g.GRANTEE AS BINARY) = p.grantee AND g.PRIVILEGE_TYPE = 'SELECT'
          AND CAST(g.TABLE_SCHEMA AS BINARY) = c.db_key AND CAST(g.TABLE_NAME AS BINARY) = c.table_key
    ) OR EXISTS (
        SELECT 1 FROM information_schema.SCHEMA_PRIVILEGES AS g
        WHERE CAST(g.GRANTEE AS BINARY) = p.grantee AND g.PRIVILEGE_TYPE = 'SELECT'
          AND CAST(g.TABLE_SCHEMA AS BINARY) = c.db_key
          AND (@@GLOBAL.partial_revokes OR (LOCATE('%', g.TABLE_SCHEMA) = 0 AND LOCATE('_', g.TABLE_SCHEMA) = 0))
    ) OR (
        NOT @@GLOBAL.partial_revokes AND EXISTS (
            SELECT 1 FROM information_schema.USER_PRIVILEGES AS g
            WHERE CAST(g.GRANTEE AS BINARY) = p.grantee AND g.PRIVILEGE_TYPE = 'SELECT'
        )
    )
),
owned AS (
    SELECT t.db_name, t.table_name FROM source_scope AS t
    JOIN readable AS r
      ON CAST(t.db_name AS BINARY) = r.db_key AND CAST(t.table_name AS BINARY) = r.table_key
),
checked_keys AS (
    SELECT k.*,
           (k.REFERENCED_TABLE_NAME IS NULL OR EXISTS (
               SELECT 1 FROM information_schema.TABLES AS t
               JOIN information_schema.COLUMNS AS c
                 ON CAST(t.TABLE_SCHEMA AS BINARY) = CAST(c.TABLE_SCHEMA AS BINARY)
                AND CAST(t.TABLE_NAME AS BINARY) = CAST(c.TABLE_NAME AS BINARY)
               JOIN readable AS r
                 ON CAST(t.TABLE_SCHEMA AS BINARY) = r.db_key AND CAST(t.TABLE_NAME AS BINARY) = r.table_key
               WHERE t.TABLE_SCHEMA = k.REFERENCED_TABLE_SCHEMA
                 AND t.TABLE_NAME = k.REFERENCED_TABLE_NAME AND t.TABLE_TYPE = 'BASE TABLE'
                 AND r.db_key = CAST(k.REFERENCED_TABLE_SCHEMA AS BINARY)
                 AND r.table_key = CAST(k.REFERENCED_TABLE_NAME AS BINARY)
                 AND CAST(c.COLUMN_NAME AS BINARY) = CAST(k.REFERENCED_COLUMN_NAME AS BINARY)
            )) AS target_visible
    FROM key_rows AS k
    JOIN owned AS t
      ON CAST(k.db_name AS BINARY) = CAST(t.db_name AS BINARY)
     AND CAST(k.table_name AS BINARY) = CAST(t.table_name AS BINARY)
),
evidence AS (
    SELECT 0 AS row_kind, t.table_name AS owner_table, 0 AS pos,
           NULL AS member_name, NULL AS detail, NULL AS nullable_flag, NULL AS extra_flags,
           NULL AS target_db, NULL AS target_table, NULL AS target_col
    FROM owned AS t
    UNION ALL
    SELECT 1, t.table_name, CAST(c.ORDINAL_POSITION AS SIGNED),
           c.COLUMN_NAME, c.COLUMN_TYPE, c.IS_NULLABLE, c.EXTRA, NULL, NULL, NULL
    FROM owned AS t
    JOIN information_schema.COLUMNS AS c
      ON c.TABLE_SCHEMA = t.db_name AND c.TABLE_NAME = t.table_name
      AND CAST(c.TABLE_SCHEMA AS BINARY) = CAST(t.db_name AS BINARY)
      AND CAST(c.TABLE_NAME AS BINARY) = CAST(t.table_name AS BINARY)
    UNION ALL
    SELECT 2, t.table_name, 0, k.CONSTRAINT_NAME, k.CONSTRAINT_TYPE, NULL, NULL, NULL, NULL, NULL
    FROM owned AS t
    JOIN information_schema.TABLE_CONSTRAINTS AS k
      ON k.TABLE_SCHEMA = t.db_name AND k.TABLE_NAME = t.table_name
      AND CAST(k.TABLE_SCHEMA AS BINARY) = CAST(t.db_name AS BINARY)
      AND CAST(k.TABLE_NAME AS BINARY) = CAST(t.table_name AS BINARY)
      AND CAST(k.CONSTRAINT_SCHEMA AS BINARY) = CAST(t.db_name AS BINARY)
    WHERE k.CONSTRAINT_TYPE IN ('PRIMARY KEY', 'FOREIGN KEY')
    UNION ALL
    SELECT 3, k.table_name, CAST(k.ORDINAL_POSITION AS SIGNED),
           k.COLUMN_NAME, k.CONSTRAINT_NAME, NULL, NULL,
           k.REFERENCED_TABLE_SCHEMA, k.REFERENCED_TABLE_NAME, k.REFERENCED_COLUMN_NAME
    FROM checked_keys AS k WHERE k.target_visible
    UNION ALL
    SELECT 4, NULL, 0, NULL, NULL, NULL, NULL, NULL, NULL, NULL
    WHERE EXISTS (SELECT 1 FROM requested AS r WHERE NOT EXISTS (
        SELECT 1 FROM owned AS t
        WHERE CAST(CONVERT(t.table_name USING utf8mb4) AS BINARY) = CAST(r.wanted_name AS BINARY)
    )) OR EXISTS (SELECT 1 FROM checked_keys AS k WHERE NOT k.target_visible)
)
SELECT row_kind, CONVERT(owner_table USING utf8mb4) AS owner_table, pos,
       CONVERT(member_name USING utf8mb4) AS member_name,
       CONVERT(detail USING utf8mb4) AS detail, nullable_flag, extra_flags,
       CONVERT(target_db USING utf8mb4) AS target_db,
       CONVERT(target_table USING utf8mb4) AS target_table,
       CONVERT(target_col USING utf8mb4) AS target_col
FROM evidence
"#;

fn invalid() -> DriverError {
    DriverError::InvalidConfig("Invalid or oversized MySQL ER catalog request".into())
}

fn incomplete() -> DriverError {
    DriverError::QueryFailed("Could not read complete MySQL ER metadata".into())
}

fn not_visible() -> DriverError {
    DriverError::QueryFailed("Full SELECT visibility of requested MySQL tables and their foreign-key targets could not be established".into())
}

fn unsupported() -> DriverError {
    DriverError::Unsupported("ER catalog snapshots require a supported MySQL transactional dictionary".into())
}

fn valid_name(s: &str) -> bool {
    !s.is_empty() && !s.contains('\0') && s.len() <= 256
        && s.chars().count() <= 64 && s.chars().all(|ch| u32::from(ch) < 0x10000)
}

fn requested<'a>(database: &str, schema: Option<&str>, tables: &'a [String])
    -> Result<BTreeSet<&'a str>, DriverError>
{
    // MySQL has one namespace level: the explicit database is the physical
    // schema. In particular an omitted name cannot mean the session default.
    if schema.is_some() || !valid_name(database) || tables.is_empty() || tables.len() > MAX_TABLES {
        return Err(invalid());
    }
    let mut names = BTreeSet::new();
    for table in tables {
        if !valid_name(table) || !names.insert(table.as_str()) {
            return Err(invalid());
        }
    }
    Ok(names)
}

fn supported_dictionary(version: &str, comment: &str) -> bool {
    let mut numbers = version.split(|ch: char| !ch.is_ascii_digit());
    let family = (numbers.next().and_then(|v| v.parse::<u32>().ok()),
        numbers.next().and_then(|v| v.parse::<u32>().ok()),
        numbers.next().and_then(|v| v.parse::<u32>().ok()));
    let version = version.to_ascii_lowercase();
    let comment = comment.to_ascii_lowercase();
    // Early MySQL 8 versions can omit invisible key members from KCU.
    matches!(family, (Some(8), Some(0), Some(30..)) | (Some(8), Some(1..), Some(_))
        | (Some(9), Some(_), Some(_)))
        && !version.contains("mariadb")
        && (comment.starts_with("mysql community server")
            || comment.starts_with("mysql enterprise server")
            || comment.starts_with("mysql commercial server"))
}

pub(super) async fn read(
    driver: &MysqlDriver,
    handle: &ConnectionHandle,
    database: &str,
    schema: Option<&str>,
    tables: &[String],
) -> Result<Vec<ErTableMetadata>, DriverError> {
    if driver.is_mariadb {
        return Err(unsupported());
    }
    let names = requested(database, schema, tables)?;
    // Honor the same exact normal/pinned session acquisition as richer
    // metadata. No USE, no table reads and no explicit metadata locks.
    let mut connection = crate::session_connection::for_session(driver, handle).await?;
    let (version, comment): (String, String) =
        sqlx::query_as("SELECT VERSION(), @@version_comment").fetch_one(&mut *connection)
            .await.map_err(|_| incomplete())?;
    if !supported_dictionary(&version, &comment) {
        return Err(unsupported());
    }
    let manifest = serde_json::to_string(&names).map_err(|_| invalid())?;
    let mut evidence = Evidence::new(database, names);
    let mut rows = sqlx::query(SQL).bind(manifest).bind(database).bind(database).fetch(&mut *connection);
    let mut count = 0usize;
    while let Some(row) = rows.try_next().await.map_err(|_| incomplete())? {
        count += 1;
        if count > MAX_ROWS {
            return Err(incomplete());
        }
        evidence.add(decode(&row)?)?;
    }
    evidence.finish()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum KeyKind {
    Primary,
    Foreign,
}

struct ColumnEvidence {
    name: String,
    sql_type: String,
    nullable: bool,
    visible: bool,
}

#[derive(Clone)]
struct KeyMember {
    column: String,
    target: Option<(ErRelationIdentity, String)>,
}

enum RowEvidence {
    Table,
    Column(usize, ColumnEvidence),
    Constraint(String, KeyKind),
    KeyMember(String, usize, KeyMember),
}

fn text(row: &MySqlRow, key: &str) -> Result<Option<String>, DriverError> {
    // Never repair invalid bytes or turn a decode failure into SQL NULL.
    match row.try_get::<Option<String>, _>(key) {
        Ok(value) => Ok(value),
        Err(_) => row.try_get::<Option<Vec<u8>>, _>(key).map_err(|_| incomplete())?
            .map(|bytes| String::from_utf8(bytes).map_err(|_| incomplete())).transpose(),
    }
}

fn required(row: &MySqlRow, key: &str) -> Result<String, DriverError> {
    text(row, key)?.filter(|value| !value.is_empty()).ok_or_else(incomplete)
}

fn identified(row: &MySqlRow, key: &str) -> Result<String, DriverError> {
    required(row, key).and_then(|value| valid_name(&value).then_some(value).ok_or_else(incomplete))
}

fn position(row: &MySqlRow) -> Result<usize, DriverError> {
    let pos: i64 = row.try_get("pos").map_err(|_| incomplete())?;
    usize::try_from(pos).ok().filter(|&pos| pos > 0).ok_or_else(incomplete)
}

fn decode(row: &MySqlRow) -> Result<(String, RowEvidence), DriverError> {
    let kind: i64 = row.try_get("row_kind").map_err(|_| incomplete())?;
    if kind == 4 {
        return Err(not_visible());
    }
    let owner = identified(row, "owner_table")?;
    let evidence = match kind {
        0 => RowEvidence::Table,
        1 => {
            let nullable = match required(row, "nullable_flag")?.as_str() {
                "YES" => true,
                "NO" => false,
                _ => return Err(incomplete()),
            };
            let extra = text(row, "extra_flags")?.ok_or_else(incomplete)?;
            RowEvidence::Column(position(row)?, ColumnEvidence {
                name: identified(row, "member_name")?,
                sql_type: required(row, "detail")?,
                nullable,
                visible: !extra.split_ascii_whitespace().any(|token| token.eq_ignore_ascii_case("invisible")),
            })
        }
        2 => {
            let kind = match required(row, "detail")?.as_str() {
                "PRIMARY KEY" => KeyKind::Primary,
                "FOREIGN KEY" => KeyKind::Foreign,
                _ => return Err(incomplete()),
            };
            RowEvidence::Constraint(identified(row, "member_name")?, kind)
        }
        3 => {
            let target = match (text(row, "target_db")?, text(row, "target_table")?, text(row, "target_col")?) {
                (None, None, None) => None,
                (Some(database), Some(table), Some(column))
                    if [&database, &table, &column].into_iter().all(|value| valid_name(value)) =>
                {
                    Some((ErRelationIdentity { database, schema: None, table }, column))
                }
                _ => return Err(incomplete()),
            };
            RowEvidence::KeyMember(identified(row, "detail")?, position(row)?, KeyMember {
                column: identified(row, "member_name")?,
                target,
            })
        }
        _ => return Err(incomplete()),
    };
    Ok((owner, evidence))
}

#[derive(Default)]
struct TableEvidence {
    seen: bool,
    columns: BTreeMap<usize, ColumnEvidence>,
    constraints: BTreeMap<String, KeyKind>,
    keys: BTreeMap<String, BTreeMap<usize, KeyMember>>,
}

struct Evidence<'a> {
    database: &'a str,
    tables: BTreeMap<&'a str, TableEvidence>,
}

fn complete_positions<T>(values: &BTreeMap<usize, T>) -> bool {
    !values.is_empty() && values.keys().copied().eq(1..=values.len())
}

impl<'a> Evidence<'a> {
    fn new(database: &'a str, names: BTreeSet<&'a str>) -> Self {
        Self {
            database,
            tables: names.into_iter().map(|name| (name, TableEvidence::default())).collect(),
        }
    }

    fn add(&mut self, (owner, row): (String, RowEvidence)) -> Result<(), DriverError> {
        let table = self.tables.get_mut(owner.as_str()).ok_or_else(incomplete)?;
        let duplicate = match row {
            RowEvidence::Table => std::mem::replace(&mut table.seen, true),
            RowEvidence::Column(pos, col) => table.columns.insert(pos, col).is_some(),
            RowEvidence::Constraint(id, kind) => table.constraints.insert(id, kind).is_some(),
            RowEvidence::KeyMember(id, pos, member) =>
                table.keys.entry(id).or_default().insert(pos, member).is_some(),
        };
        if duplicate { Err(incomplete()) } else { Ok(()) }
    }

    fn finish(self) -> Result<Vec<ErTableMetadata>, DriverError> {
        self.tables.into_iter().map(|(table, rows)| assemble(self.database, table, rows)).collect()
    }
}

fn assemble(database: &str, table: &str, mut rows: TableEvidence) -> Result<ErTableMetadata, DriverError> {
    if !rows.seen || !complete_positions(&rows.columns) || rows.constraints.len() != rows.keys.len() {
        return Err(incomplete());
    }
    let known_cols: BTreeSet<_> = rows.columns.values().map(|col| col.name.as_str()).collect();
    if known_cols.len() != rows.columns.len() {
        return Err(incomplete());
    }
    let mut primary_keys = Vec::new();
    let mut foreign_keys = Vec::new();
    for (name, kind) in rows.constraints {
        let members = rows.keys.remove(&name).filter(complete_positions).ok_or_else(incomplete)?;
        let mut from_set = BTreeSet::new();
        if !members.values().all(|member| known_cols.contains(member.column.as_str()) && from_set.insert(member.column.as_str())) {
            return Err(incomplete());
        }
        match kind {
            KeyKind::Primary => {
                if !primary_keys.is_empty() || members.values().any(|member| member.target.is_some()) {
                    return Err(incomplete());
                }
                primary_keys = members.into_values().map(|member| member.column).collect();
            }
            KeyKind::Foreign => {
                let mut members = members.into_values();
                let first = members.next().ok_or_else(incomplete)?;
                let (target, first_target) = first.target.ok_or_else(incomplete)?;
                let mut src = vec![first.column];
                let mut dest = vec![Some(first_target)];
                for member in members {
                    let (to, col) = member.target.ok_or_else(incomplete)?;
                    if to != target { return Err(incomplete()); }
                    src.push(member.column);
                    dest.push(Some(col));
                }
                // Preserve even an invisible source/destination member's
                // true pairing; the UI must not invent another row anchor.
                foreign_keys.push(ErForeignKeyMetadata { target, columns: src, target_columns: dest });
            }
        }
    }
    let columns: Vec<_> = rows.columns.into_values().filter(|col| col.visible).map(|col| {
        let is_primary_key = primary_keys.contains(&col.name);
        ErColumnMetadata { name: col.name, data_type: col.sql_type, nullable: col.nullable, is_primary_key }
    }).collect();
    if columns.is_empty() { return Err(incomplete()); }
    Ok(ErTableMetadata {
            prediction: datazen_driver_api::ErPredictionMetadata::Unsupported,
        relation: ErRelationIdentity { database: database.to_owned(), schema: None, table: table.to_owned() },
        columns, primary_keys, foreign_keys,
    })
}

#[cfg(test)]
#[path = "er_catalog_tests.rs"]
mod tests;
