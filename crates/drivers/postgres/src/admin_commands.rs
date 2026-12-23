use crate::postgres::PostgresDriver;
use datazen_driver_api::*;
use serde_json::json;
use sqlx::{Executor, Row};

pub fn pg_admin_command_definitions() -> Vec<DriverCommandDefinition> {
    let mut cmds = vec![
        query_command_definition(),
        explain_command_definition(),
        execute_command_definition(),
        query_stream_command_definition(),
        datazen_driver_api::sql_dump::stream::command_definition(),
    ];

    cmds.push(DriverCommandDefinition {
        id: "server_status_snapshot".into(),
        name: "Server Status Snapshot".into(),
        description: Some(
            "Read-only snapshot of server status, trend counters, and database size".into(),
        ),
        input_schema: json!({ "type": "object", "properties": {} }),
        output_schema: None,
        permissions: vec![],
        metadata: DriverCommandMetadata::new(CommandCategory::Observe, CommandAccessLevel::Read),
    });

    cmds.push(DriverCommandDefinition {
        id: "estimate_table_rows".into(),
        name: "Estimate Table Rows".into(),
        description: Some("Cheap row estimate from pg_class statistics".into()),
        input_schema: json!({
            "type": "object",
            "properties": {
                "table": { "type": "string", "description": "Table name" },
                "schema": { "type": "string", "description": "Schema name (defaults to public)" }
            },
            "required": ["table"]
        }),
        output_schema: None,
        permissions: vec![],
        metadata: DriverCommandMetadata::new(CommandCategory::Observe, CommandAccessLevel::Read),
    });

    cmds.push(DriverCommandDefinition {
        id: "create_database".into(),
        name: "Create Database".into(),
        description: Some("Create a new PostgreSQL database".into()),
        input_schema: json!({
            "type": "object",
            "properties": {
                "name": { "type": "string", "description": "Database name" },
                "encoding": {
                    "type": "string",
                    "description": "Character encoding (e.g. UTF8)",
                    "examples": ["UTF8"]
                },
                "owner": {
                    "type": "string",
                    "description": "Database owner role",
                    "examples": ["postgres"]
                }
            },
            "required": ["name"]
        }),
        output_schema: None,
        permissions: vec![],
        metadata: DriverCommandMetadata::new(CommandCategory::Admin, CommandAccessLevel::HighRisk),
    });

    cmds.push(DriverCommandDefinition {
        id: "create_schema".into(),
        name: "Create Schema".into(),
        description: Some("Create a new schema in the current database".into()),
        input_schema: json!({
            "type": "object",
            "properties": {
                "name": { "type": "string", "description": "Schema name" },
                "owner": {
                    "type": "string",
                    "description": "Schema owner role",
                    "examples": ["postgres"]
                }
            },
            "required": ["name"]
        }),
        output_schema: None,
        permissions: vec![],
        metadata: DriverCommandMetadata::new(CommandCategory::Admin, CommandAccessLevel::HighRisk),
    });

    cmds.push(DriverCommandDefinition {
        id: "create_user".into(),
        name: "Create User".into(),
        description: Some("Create a new PostgreSQL user (role with LOGIN)".into()),
        input_schema: json!({
            "type": "object",
            "properties": {
                "username": { "type": "string", "description": "Username" },
                "password": { "type": "string", "description": "Password" }
            },
            "required": ["username"]
        }),
        output_schema: None,
        permissions: vec![],
        metadata: DriverCommandMetadata::new(CommandCategory::Admin, CommandAccessLevel::HighRisk),
    });

    cmds.push(DriverCommandDefinition {
        id: "grant_privileges".into(),
        name: "Grant Privileges".into(),
        description: Some("Grant privileges to a user on a database".into()),
        input_schema: json!({
            "type": "object",
            "properties": {
                "username": { "type": "string", "description": "Target user/role" },
                "database": { "type": "string", "description": "Target database (empty for all)" },
                "privileges": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "Privileges to grant (e.g. SELECT, INSERT, UPDATE, DELETE, CREATE, ALL PRIVILEGES)"
                },
                "grantOption": { "type": "boolean", "description": "WITH GRANT OPTION" }
            },
            "required": ["username", "privileges"],
            "x-datazen": {
                "privilegeGroups": [
                    {
                        "label": "Table",
                        "privileges": [
                            "SELECT",
                            "INSERT",
                            "UPDATE",
                            "DELETE",
                            "TRUNCATE",
                            "REFERENCES",
                            "TRIGGER"
                        ]
                    },
                    {
                        "label": "Database",
                        "privileges": ["CONNECT", "CREATE", "TEMPORARY"]
                    }
                ]
            }
        }),
        output_schema: None,
        permissions: vec![],
        metadata: DriverCommandMetadata::new(CommandCategory::Admin, CommandAccessLevel::HighRisk),
    });

    cmds.push(DriverCommandDefinition {
        id: "drop_user".into(),
        name: "Drop User".into(),
        description: Some("Drop a PostgreSQL user (role)".into()),
        input_schema: json!({
            "type": "object",
            "properties": {
                "username": { "type": "string", "description": "Username to drop" }
            },
            "required": ["username"],
            "x-datazen": { "roleDropReassignsOwnership": true }
        }),
        output_schema: None,
        permissions: vec![],
        metadata: DriverCommandMetadata::new(CommandCategory::Admin, CommandAccessLevel::HighRisk),
    });

    cmds.push(DriverCommandDefinition {
        id: "revoke_privileges".into(),
        name: "Revoke Privileges".into(),
        description: Some("Revoke privileges from a user".into()),
        input_schema: json!({
            "type": "object",
            "properties": {
                "username": { "type": "string", "description": "Target user/role" },
                "database": { "type": "string", "description": "Target database (empty for current)" },
                "privileges": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "Privileges to revoke"
                }
            },
            "required": ["username", "privileges"]
        }),
        output_schema: None,
        permissions: vec![],
        metadata: DriverCommandMetadata::new(CommandCategory::Admin, CommandAccessLevel::HighRisk),
    });

    cmds.push(DriverCommandDefinition {
        id: "revoke_table_privilege".into(),
        name: "Revoke Table Privilege".into(),
        description: Some("Revoke one privilege on a schema-qualified table".into()),
        input_schema: json!({
            "type": "object",
            "properties": {
                "username": { "type": "string", "minLength": 1 },
                "schema": { "type": "string", "minLength": 1 },
                "table": { "type": "string", "minLength": 1 },
                "privilege": { "type": "string", "minLength": 1 }
            },
            "required": ["username", "schema", "table", "privilege"],
            "additionalProperties": false
        }),
        output_schema: None,
        permissions: vec![],
        metadata: DriverCommandMetadata::new(CommandCategory::Admin, CommandAccessLevel::HighRisk)
            .hide_from_workflow(),
    });

    cmds.push(DriverCommandDefinition {
        id: "drop_schema".into(),
        name: "Drop Schema".into(),
        description: Some("Drop a schema from the current database".into()),
        input_schema: json!({
            "type": "object",
            "properties": {
                "name": { "type": "string", "description": "Schema name to drop" },
                "cascade": { "type": "boolean", "description": "CASCADE (drop dependent objects)" },
                "database": { "type": "string", "minLength": 1, "description": "Database containing the schema" }
            },
            "required": ["name"]
        }),
        output_schema: None,
        permissions: vec![],
        metadata: DriverCommandMetadata::new(CommandCategory::Admin, CommandAccessLevel::HighRisk),
    });

    cmds.push(DriverCommandDefinition {
        id: "drop_database".into(),
        name: "Drop Database".into(),
        description: Some("Drop a PostgreSQL database".into()),
        input_schema: json!({
            "type": "object",
            "properties": {
                "name": { "type": "string", "description": "Database name to drop" }
            },
            "required": ["name"]
        }),
        output_schema: None,
        permissions: vec![],
        metadata: DriverCommandMetadata::new(CommandCategory::Admin, CommandAccessLevel::HighRisk),
    });

    cmds.push(DriverCommandDefinition {
        id: "list_processes".into(),
        name: "List Processes".into(),
        description: Some("List active server processes / sessions".into()),
        input_schema: json!({
            "type": "object",
            "properties": {},
            "x-datazen": {
                "columns": [
                    { "id": "pid", "name": "PID" },
                    { "id": "user", "name": "User" },
                    { "id": "database", "name": "Database" },
                    { "id": "client", "name": "Client" },
                    { "id": "state", "name": "State" },
                    { "id": "query", "name": "Query" },
                    { "id": "durationMs", "name": "Duration (ms)" }
                ]
            }
        }),
        output_schema: None,
        permissions: vec![],
        metadata: DriverCommandMetadata::new(CommandCategory::Observe, CommandAccessLevel::Read),
    });

    cmds.push(DriverCommandDefinition {
        id: "kill_process".into(),
        name: "Kill Process".into(),
        description: Some("Cancel or terminate a backend process by PID".into()),
        input_schema: json!({
            "type": "object",
            "properties": {
                "pid": { "type": "integer", "description": "Backend PID" },
                "force": { "type": "boolean", "description": "Use pg_terminate_backend instead of pg_cancel_backend" }
            },
            "required": ["pid"]
        }),
        output_schema: None,
        permissions: vec![],
        metadata: DriverCommandMetadata::new(CommandCategory::Admin, CommandAccessLevel::HighRisk),
    });

    cmds.extend(schema_catalog_command_definitions());
    cmds.extend(schema_object_command_definitions());

    cmds
}

const PG_DATABASE_PRIVILEGES: &[&str] = &["CONNECT", "CREATE", "TEMPORARY", "TEMP"];
const PG_TABLE_PRIVILEGES: &[&str] = &[
    "SELECT",
    "INSERT",
    "UPDATE",
    "DELETE",
    "TRUNCATE",
    "REFERENCES",
    "TRIGGER",
    "MAINTAIN",
    "ALL",
    "ALL PRIVILEGES",
];

fn is_database_privilege(p: &str) -> bool {
    PG_DATABASE_PRIVILEGES.contains(&p.to_uppercase().as_str())
}

fn privilege_list(input: &serde_json::Value) -> Result<Vec<&'static str>, DriverError> {
    let requested = input["privileges"]
        .as_array()
        .ok_or_else(|| DriverError::InvalidConfig("privileges array is required".into()))?;
    if requested.is_empty() {
        return Err(DriverError::InvalidConfig(
            "at least one privilege is required".into(),
        ));
    }
    requested
        .iter()
        .map(|p| {
            let name = p
                .as_str()
                .ok_or_else(|| DriverError::InvalidConfig("privilege name is required".into()))?;
            PG_DATABASE_PRIVILEGES
                .iter()
                .chain(PG_TABLE_PRIVILEGES)
                .copied()
                .find(|valid| valid.eq_ignore_ascii_case(name.trim()))
                .ok_or_else(|| DriverError::InvalidConfig("unknown PostgreSQL privilege".into()))
        })
        .collect()
}

fn admin_literal(value: &str) -> String {
    let quoted = value.replace('\'', "''");
    if quoted.contains('\\') {
        format!("E'{}'", quoted.replace('\\', "\\\\"))
    } else {
        format!("'{quoted}'")
    }
}

pub fn build_admin_sql(command: &str, input: &serde_json::Value) -> Result<String, DriverError> {
    match command {
        "drop_database" => {
            let name = input["name"]
                .as_str()
                .ok_or_else(|| DriverError::InvalidConfig("name is required".into()))?;
            Ok(format!("DROP DATABASE {}", quote_ident(name)))
        }
        "drop_schema" => {
            let name = input["name"]
                .as_str()
                .ok_or_else(|| DriverError::InvalidConfig("name is required".into()))?;
            let cascade = input["cascade"].as_bool().unwrap_or(false);
            let mut sql = format!("DROP SCHEMA {}", quote_ident(name));
            if cascade {
                sql.push_str(" CASCADE");
            }
            Ok(sql)
        }
        "create_database" => {
            let name = input["name"]
                .as_str()
                .ok_or_else(|| DriverError::InvalidConfig("name is required".into()))?;
            let mut sql = format!("CREATE DATABASE {}", quote_ident(name));
            if let Some(encoding) = input["encoding"].as_str() {
                sql.push_str(&format!(" ENCODING {}", admin_literal(encoding)));
            }
            if let Some(owner) = input["owner"].as_str() {
                sql.push_str(&format!(" OWNER {}", quote_ident(owner)));
            }
            Ok(sql)
        }
        "create_schema" => {
            let name = input["name"]
                .as_str()
                .ok_or_else(|| DriverError::InvalidConfig("name is required".into()))?;
            let mut sql = format!("CREATE SCHEMA {}", quote_ident(name));
            if let Some(owner) = input["owner"].as_str() {
                sql.push_str(&format!(" AUTHORIZATION {}", quote_ident(owner)));
            }
            Ok(sql)
        }
        "create_user" => {
            let username = input["username"]
                .as_str()
                .ok_or_else(|| DriverError::InvalidConfig("username is required".into()))?;
            let mut sql = format!("CREATE ROLE {} WITH LOGIN", quote_ident(username));
            if let Some(password) = input["password"].as_str() {
                sql.push_str(&format!(" PASSWORD {}", admin_literal(password)));
            }
            Ok(sql)
        }
        "drop_user" => {
            let username = input["username"]
                .as_str()
                .ok_or_else(|| DriverError::InvalidConfig("username is required".into()))?;
            let q = quote_ident(username);
            Ok(format!(
                "REASSIGN OWNED BY {q} TO CURRENT_USER; DROP OWNED BY {q}; DROP ROLE {q}"
            ))
        }
        "revoke_table_privilege" => {
            let identifier = |field: &str| {
                input[field]
                    .as_str()
                    .filter(|name| !name.is_empty())
                    .map(quote_ident)
                    .ok_or_else(|| DriverError::InvalidConfig(format!("{field} is required")))
            };
            let requested = input["privilege"].as_str().unwrap_or_default();
            let privilege = PG_TABLE_PRIVILEGES
                .iter()
                .copied()
                .filter(|name| !name.starts_with("ALL"))
                .find(|name| name.eq_ignore_ascii_case(requested))
                .ok_or_else(|| {
                    DriverError::InvalidConfig("unknown PostgreSQL table privilege".into())
                })?;
            let schema = identifier("schema")?;
            let table = identifier("table")?;
            let user = identifier("username")?;
            Ok(format!(
                "REVOKE {privilege} ON TABLE {schema}.{table} FROM {user}"
            ))
        }
        "revoke_privileges" => {
            let username = input["username"]
                .as_str()
                .ok_or_else(|| DriverError::InvalidConfig("username is required".into()))?;
            let privileges = privilege_list(input)?;
            let database = input["database"].as_str().unwrap_or("");
            let db_privs: Vec<&str> = privileges
                .iter()
                .copied()
                .filter(|p| is_database_privilege(p))
                .collect();
            let tbl_privs: Vec<&str> = privileges
                .iter()
                .copied()
                .filter(|p| !is_database_privilege(p))
                .collect();

            let mut stmts = Vec::new();

            if !db_privs.is_empty() {
                if database.is_empty() {
                    return Err(DriverError::InvalidConfig(
                        "database is required for database privileges".into(),
                    ));
                }
                stmts.push(format!(
                    "REVOKE {} ON DATABASE {} FROM {}",
                    db_privs.join(", "),
                    quote_ident(database),
                    quote_ident(username),
                ));
            }

            if !tbl_privs.is_empty() {
                stmts.push(format!(
                    "REVOKE {} ON ALL TABLES IN SCHEMA public FROM {}",
                    tbl_privs.join(", "),
                    quote_ident(username),
                ));
            }

            Ok(stmts.join("; "))
        }
        "grant_privileges" => {
            let username = input["username"]
                .as_str()
                .ok_or_else(|| DriverError::InvalidConfig("username is required".into()))?;
            let privileges = privilege_list(input)?;
            let database = input["database"].as_str().unwrap_or("");
            let grant_option = input["grantOption"].as_bool().unwrap_or(false);
            let grant_suffix = if grant_option {
                " WITH GRANT OPTION"
            } else {
                ""
            };

            let db_privs: Vec<&str> = privileges
                .iter()
                .copied()
                .filter(|p| is_database_privilege(p))
                .collect();
            let tbl_privs: Vec<&str> = privileges
                .iter()
                .copied()
                .filter(|p| !is_database_privilege(p))
                .collect();

            let mut stmts = Vec::new();

            if !db_privs.is_empty() {
                if database.is_empty() {
                    return Err(DriverError::InvalidConfig(
                        "database is required for database privileges".into(),
                    ));
                }
                stmts.push(format!(
                    "GRANT {} ON DATABASE {} TO {}{}",
                    db_privs.join(", "),
                    quote_ident(database),
                    quote_ident(username),
                    grant_suffix,
                ));
            }

            if !tbl_privs.is_empty() {
                stmts.push(format!(
                    "GRANT {} ON ALL TABLES IN SCHEMA public TO {}{}",
                    tbl_privs.join(", "),
                    quote_ident(username),
                    grant_suffix,
                ));
            }

            Ok(stmts.join("; "))
        }
        _ => Err(DriverError::Unsupported(format!(
            "unsupported admin command: {command}"
        ))),
    }
}

pub async fn execute_pg_admin_command(
    conn: &mut sqlx::PgConnection,
    command: &str,
    input: serde_json::Value,
) -> Result<CommandResult, DriverError> {
    match command {
        "server_status_snapshot" => fetch_pg_server_status(conn).await,
        "estimate_table_rows" => estimate_pg_table_rows(conn, &input).await,
        "list_processes" => fetch_pg_process_list(conn).await,
        "kill_process" => kill_pg_process(conn, &input).await,
        _ => execute_pg_admin_sql(conn, command, input).await,
    }
}

/// Drop a PostgreSQL database.
///
/// `DROP DATABASE` fails if the target is the currently-open database or if any
/// backend is still connected to it. Unlike other admin commands this therefore
/// can't run on the handle's own conn when that conn is attached to the target:
/// we pick a safe sentinel database, move the handle's conn onto it if needed,
/// terminate any remaining backends on the target, and only then drop it.
pub(crate) async fn drop_database_impl(
    driver: &PostgresDriver,
    handle: &ConnectionHandle,
    input: &serde_json::Value,
) -> Result<CommandResult, DriverError> {
    let name = input["name"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| DriverError::InvalidConfig("name is required".into()))?;

    // Pick a sentinel database (≠ target) to run the drop from. The handle's own
    // pooled connection is always allowed to query pg_database regardless of the
    // target, so no reconnect is needed just to choose the sentinel.
    let sentinel = {
        // Pinned wins: a retained session already holds the pool's only
        // connection, so borrowing a second one for this catalog read waits for
        // a checkout that never returns. `pg_database` is server-global, so the
        // session's own connection answers it whatever database it is attached to.
        let mut conn = crate::session_connection::for_session(driver, handle, "").await?;
        let rows = sqlx::query(
            "SELECT datname FROM pg_database \
             WHERE datallowconn AND datname <> $1 \
             ORDER BY (datname = 'postgres') DESC, datname",
        )
        .bind(name)
        .fetch_all(&mut *conn)
        .await
        .map_err(|e| DriverError::QueryFailed(e.to_string()))?;
        // Skip the session's **own** database. `pool_for_target` answers the
        // primary pool for it, and that pool's only connection is the pinned one
        // this session is holding — dropping from there waits for a checkout
        // that never returns (30s, then "pool timed out"). Any other database
        // gets its own short-lived pool below.
        let mut chosen = None;
        for row in &rows {
            let Ok(candidate) = row.try_get::<String, _>(0) else {
                continue;
            };
            if driver.is_active_database(handle, &candidate).await {
                continue;
            }
            chosen = Some(candidate);
            break;
        }
        chosen.ok_or_else(|| {
            DriverError::QueryFailed(
                "No other database available to run DROP DATABASE from \
                 (switch to a different database first or connect to `postgres`)"
                    .to_string(),
            )
        })?
    };

    // Run the drop from a conn attached to the sentinel — never by re-pointing
    // the handle's own session (that is what used to leave every later read
    // resolving against the wrong catalog, see BUG-003). The sentinel conn is
    // released again below so we do not hold a connection to a database the user
    // may drop next.
    let sentinel_is_primary = driver.is_active_database(handle, &sentinel).await;
    let sentinel_pool = driver.pool_for_target(handle, &sentinel).await?;

    sqlx::query(
        "SELECT pg_terminate_backend(pid) FROM pg_stat_activity \
         WHERE datname = $1 AND pid <> pg_backend_pid()",
    )
    .bind(name)
    .execute(&sentinel_pool)
    .await
    .map_err(|e| DriverError::QueryFailed(e.to_string()))?;

    sentinel_pool
        .execute(format!("DROP DATABASE {}", quote_ident(name)).as_str())
        .await
        .map_err(|e| DriverError::QueryFailed(e.to_string()))?;

    if !sentinel_is_primary {
        // Best effort: a failure to close only leaks one idle conn.
        if let Err(error) = driver.close_database_pool(handle, &sentinel).await {
            tracing::warn!(%error, database = %sentinel, "failed to close sentinel conn");
        }
    }

    Ok(CommandResult {
        data: json!({ "ok": true }),
    })
}

async fn fetch_pg_process_list(
    conn: &mut sqlx::PgConnection,
) -> Result<CommandResult, DriverError> {
    let rows = sqlx::query(
        r#"
        SELECT
            pid,
            usename AS "user",
            datname AS database,
            state,
            LEFT(query, 500) AS query,
            COALESCE(EXTRACT(EPOCH FROM (now() - query_start)) * 1000, 0)::bigint AS "durationMs",
            CASE
                WHEN client_addr IS NOT NULL THEN client_addr::text
                WHEN btrim(application_name) IS NOT NULL AND btrim(application_name) <> '' THEN application_name
                ELSE '[local]'
            END AS client
        FROM pg_stat_activity
        WHERE pid <> pg_backend_pid()
        ORDER BY query_start NULLS LAST
        "#,
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(|e| DriverError::QueryFailed(e.to_string()))?;

    let processes: Vec<serde_json::Value> = rows
        .iter()
        .map(|row| {
            json!({
                "pid": row.get::<i32, _>("pid"),
                "user": row.try_get::<String, _>("user").ok(),
                "database": row.try_get::<String, _>("database").ok(),
                "state": row.try_get::<String, _>("state").ok(),
                "query": row.try_get::<String, _>("query").ok(),
                "durationMs": row.try_get::<i64, _>("durationMs").unwrap_or(0),
                "client": row.try_get::<String, _>("client").ok(),
            })
        })
        .collect();

    Ok(CommandResult {
        data: json!({ "processes": processes }),
    })
}

async fn kill_pg_process(
    conn: &mut sqlx::PgConnection,
    input: &serde_json::Value,
) -> Result<CommandResult, DriverError> {
    let pid = input["pid"]
        .as_i64()
        .and_then(|n| i32::try_from(n).ok())
        .filter(|pid| *pid > 0)
        .ok_or_else(|| DriverError::InvalidConfig("a valid PostgreSQL pid is required".into()))?;
    let force = input["force"].as_bool().unwrap_or(false);
    let sql = if force {
        "SELECT pg_terminate_backend($1)"
    } else {
        "SELECT pg_cancel_backend($1)"
    };
    let accepted: bool = sqlx::query_scalar(sql)
        .bind(pid)
        .fetch_one(&mut *conn)
        .await
        .map_err(|e| DriverError::QueryFailed(e.to_string()))?;
    Ok(CommandResult {
        data: json!({ "ok": accepted }),
    })
}

async fn fetch_pg_server_status(
    conn: &mut sqlx::PgConnection,
) -> Result<CommandResult, DriverError> {
    let max_connections: i64 =
        sqlx::query_scalar("SELECT current_setting('max_connections')::bigint")
            .fetch_one(&mut *conn)
            .await
            .unwrap_or(0);

    let row = sqlx::query(
        r#"
        SELECT
            version() AS version,
            current_database() AS database,
            EXTRACT(EPOCH FROM (now() - pg_postmaster_start_time()))::bigint AS uptime_seconds,
            (SELECT count(*)::bigint FROM pg_stat_activity) AS connections,
            (SELECT count(*)::bigint FROM pg_stat_activity WHERE state = 'active' AND pid <> pg_backend_pid()) AS active_queries,
            pg_size_pretty(pg_database_size(current_database())) AS database_size
        "#,
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(|e| DriverError::QueryFailed(e.to_string()))?;

    // 累积计数器与瞬时指标：供 Host 差分/播种折线图并渲染数据卡片（数据驱动，无则隐藏）。
    let counters = sqlx::query(
        r#"
        SELECT
            xact_commit::bigint AS xact_commit,
            xact_rollback::bigint AS xact_rollback,
            (xact_commit + xact_rollback)::bigint AS questions,
            tup_fetched::bigint AS tup_fetched,
            tup_returned::bigint AS tup_returned,
            tup_inserted::bigint AS tup_inserted,
            tup_updated::bigint AS tup_updated,
            tup_deleted::bigint AS tup_deleted,
            blks_read::bigint AS blks_read,
            blks_hit::bigint AS blks_hit,
            deadlocks::bigint AS deadlocks,
            temp_files::bigint AS temp_files,
            temp_bytes::bigint AS temp_bytes,
            (blks_read * 8192)::bigint AS bytes_in,
            (blks_hit * 8192)::bigint AS bytes_out
        FROM pg_stat_database
        WHERE datname = current_database()
        "#,
    )
    .fetch_optional(&mut *conn)
    .await
    .ok()
    .flatten();

    let xact_commit: i64 = counters
        .as_ref()
        .map(|r| r.get::<i64, _>("xact_commit"))
        .unwrap_or(0);
    let xact_rollback: i64 = counters
        .as_ref()
        .map(|r| r.get::<i64, _>("xact_rollback"))
        .unwrap_or(0);
    let questions: i64 = counters
        .as_ref()
        .map(|r| r.get::<i64, _>("questions"))
        .unwrap_or(0);
    let tup_fetched: i64 = counters
        .as_ref()
        .map(|r| r.get::<i64, _>("tup_fetched"))
        .unwrap_or(0);
    let tup_returned: i64 = counters
        .as_ref()
        .map(|r| r.get::<i64, _>("tup_returned"))
        .unwrap_or(0);
    let tup_inserted: i64 = counters
        .as_ref()
        .map(|r| r.get::<i64, _>("tup_inserted"))
        .unwrap_or(0);
    let tup_updated: i64 = counters
        .as_ref()
        .map(|r| r.get::<i64, _>("tup_updated"))
        .unwrap_or(0);
    let tup_deleted: i64 = counters
        .as_ref()
        .map(|r| r.get::<i64, _>("tup_deleted"))
        .unwrap_or(0);
    let blks_read: i64 = counters
        .as_ref()
        .map(|r| r.get::<i64, _>("blks_read"))
        .unwrap_or(0);
    let blks_hit: i64 = counters
        .as_ref()
        .map(|r| r.get::<i64, _>("blks_hit"))
        .unwrap_or(0);
    let deadlocks: i64 = counters
        .as_ref()
        .map(|r| r.get::<i64, _>("deadlocks"))
        .unwrap_or(0);
    let temp_files: i64 = counters
        .as_ref()
        .map(|r| r.get::<i64, _>("temp_files"))
        .unwrap_or(0);
    let temp_bytes: i64 = counters
        .as_ref()
        .map(|r| r.get::<i64, _>("temp_bytes"))
        .unwrap_or(0);
    let bytes_in: i64 = counters
        .as_ref()
        .map(|r| r.get::<i64, _>("bytes_in"))
        .unwrap_or(0);
    let bytes_out: i64 = counters
        .as_ref()
        .map(|r| r.get::<i64, _>("bytes_out"))
        .unwrap_or(0);

    // 缓存命中率（百分比）：blks_hit / (blks_hit + blks_read)。
    let cache_hit: Option<f64> = {
        let total = blks_hit + blks_read;
        if total > 0 {
            Some((blks_hit as f64 / total as f64) * 100.0)
        } else {
            None
        }
    };
    let cache_hit_ratio: Option<String> = cache_hit.map(|v| format!("{v:.2}%"));

    // 当前 WAL 字节数（累积）：pg_current_wal_lsn − '0/0'。无该函数（旧 PG < 10）时为 None。
    let wal_bytes: Option<i64> =
        sqlx::query_scalar("SELECT pg_wal_lsn_diff(pg_current_wal_lsn(), '0/0')::bigint")
            .fetch_optional(&mut *conn)
            .await
            .ok()
            .flatten();

    // 会话状态计数（瞬时 gauge，供「服务器会话」图：总/活跃/空闲）。
    let session_stats = sqlx::query(
        r#"
        SELECT
            count(*)::int AS total,
            count(*) FILTER (WHERE state = 'active')::int AS active,
            count(*) FILTER (WHERE state = 'idle')::int AS idle
        FROM pg_stat_activity
        "#,
    )
    .fetch_one(&mut *conn)
    .await
    .ok();
    let (session_total, session_active, session_idle) = match session_stats {
        Some(r) => (
            r.get::<i32, _>("total"),
            r.get::<i32, _>("active"),
            r.get::<i32, _>("idle"),
        ),
        None => (-1, -1, -1),
    };

    // PG14+ `sessions` 为累积会话数；旧版本无该列时省略字段（对应趋势卡自动隐藏）。
    let new_sessions: Option<i64> = sqlx::query_scalar(
        "SELECT sessions::bigint FROM pg_stat_database WHERE datname = current_database()",
    )
    .fetch_optional(&mut *conn)
    .await
    .ok()
    .flatten();

    let uptime_seconds = row.get::<i64, _>("uptime_seconds");
    let qps = if uptime_seconds > 0 {
        format!("{:.2}", questions as f64 / uptime_seconds as f64)
    } else {
        "0.00".to_string()
    };
    let txs_per_sec = if uptime_seconds > 0 {
        format!("{:.2}", questions as f64 / uptime_seconds as f64)
    } else {
        "0.00".to_string()
    };

    // PG 状态变量：由驱动决定提供哪些设置，Host 仅渲染返回数组（数据驱动分叉）。
    let pg_settings = sqlx::query(
        "SELECT name, setting FROM pg_settings WHERE unit IS NOT NULL OR source = 'configuration file' ORDER BY name LIMIT 150",
    )
    .fetch_all(&mut *conn)
    .await;
    let status_variables: Vec<serde_json::Value> = match pg_settings {
        Ok(rows) => rows
            .iter()
            .map(|r| {
                json!({
                    "name": r.get::<String, _>("name"),
                    "value": r.try_get::<String, _>("setting").ok(),
                })
            })
            .collect(),
        Err(_) => vec![],
    };

    let statement_counters = json!({
        "select": tup_fetched,
        "insert": tup_inserted,
        "update": tup_updated,
        "delete": tup_deleted,
    });

    let mut data = json!({
        "version": row.get::<String, _>("version"),
        "database": row.get::<String, _>("database"),
        "uptimeSeconds": uptime_seconds,
        "connections": row.get::<i64, _>("connections"),
        "maxConnections": max_connections,
        "activeQueries": row.get::<i64, _>("active_queries"),
        "databaseSize": row.get::<String, _>("database_size"),
        "qps": qps,
        "txsPerSec": txs_per_sec,
        "networkIn": bytes_in,
        "networkOut": bytes_out,
        "deadlocks": deadlocks,
        "tempFiles": temp_files,
        "tempBytes": temp_bytes,
        "sessionTotal": session_total,
        "sessionActive": session_active,
        "sessionIdle": session_idle,
        "questionsCounter": questions,
        "xactCommitCounter": xact_commit,
        "xactRollbackCounter": xact_rollback,
        "blksReadCounter": blks_read,
        "blksHitCounter": blks_hit,
        "tupFetchedCounter": tup_fetched,
        "tupReturnedCounter": tup_returned,
        "tupInsertedCounter": tup_inserted,
        "tupUpdatedCounter": tup_updated,
        "tupDeletedCounter": tup_deleted,
        "tempBytesCounter": temp_bytes,
        "bytesInCounter": bytes_in,
        "bytesOutCounter": bytes_out,
        "statementCounters": statement_counters,
        "statusVariables": status_variables,
    });
    if let Some(hit) = cache_hit_ratio {
        data["cacheHitRatio"] = json!(hit);
    }
    if let Some(wal) = wal_bytes {
        data["walBytes"] = json!(wal);
    }
    if let Some(sessions) = new_sessions {
        data["newSessionsCounter"] = json!(sessions);
    }

    Ok(CommandResult { data })
}

async fn estimate_pg_table_rows(
    conn: &mut sqlx::PgConnection,
    input: &serde_json::Value,
) -> Result<CommandResult, DriverError> {
    let table = input["table"]
        .as_str()
        .ok_or_else(|| DriverError::InvalidConfig("table is required".into()))?;
    let schema = input["schema"].as_str().unwrap_or("public");

    let row = sqlx::query(
        r#"
        SELECT COALESCE(c.reltuples, 0)::bigint AS estimated_rows
        FROM pg_class c
        JOIN pg_namespace n ON n.oid = c.relnamespace
        WHERE c.relkind = 'r'
          AND c.relname = $1
          AND n.nspname = $2
        "#,
    )
    .bind(table)
    .bind(schema)
    .fetch_optional(&mut *conn)
    .await
    .map_err(|e| DriverError::QueryFailed(e.to_string()))?;

    let estimated_rows = row.map(|r| r.get::<i64, _>("estimated_rows")).unwrap_or(0);

    Ok(CommandResult {
        data: json!({ "estimatedRows": estimated_rows }),
    })
}

async fn execute_pg_admin_sql(
    conn: &mut sqlx::PgConnection,
    command: &str,
    mut input: serde_json::Value,
) -> Result<CommandResult, DriverError> {
    use sqlx::Executor;
    if matches!(command, "grant_privileges" | "revoke_privileges")
        && input["database"].as_str().is_none_or(str::is_empty)
        && privilege_list(&input)?
            .iter()
            .any(|p| is_database_privilege(p))
    {
        let current: String = sqlx::query_scalar("SELECT current_database()")
            .fetch_one(&mut *conn)
            .await
            .map_err(|e| DriverError::QueryFailed(e.to_string()))?;
        input["database"] = json!(current);
    }
    if command == "drop_user" {
        let username = input["username"].as_str().unwrap_or_default();
        let is_actor: bool =
            sqlx::query_scalar("SELECT $1 = current_user::text OR $1 = session_user::text")
                .bind(username)
                .fetch_one(&mut *conn)
                .await
                .map_err(|e| DriverError::QueryFailed(e.to_string()))?;
        if is_actor {
            return Err(DriverError::InvalidConfig(
                "Cannot drop the active PostgreSQL role".into(),
            ));
        }
    }
    let sql = build_admin_sql(command, &input)?;
    // PostgreSQL, not a string delimiter, decides statement boundaries.
    // Role passwords and identifiers can legitimately contain semicolons.
    conn.execute(sql.as_str())
        .await
        .map_err(|e| DriverError::QueryFailed(e.to_string()))?;
    Ok(CommandResult {
        data: json!({ "ok": true }),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_definitions_include_admin_commands() {
        let defs = pg_admin_command_definitions();
        let ids: Vec<&str> = defs.iter().map(|d| d.id.as_str()).collect();
        assert!(ids.contains(&"query"));
        assert!(ids.contains(&"execute"));
        assert!(ids.contains(&"query_stream"));
        assert!(ids.contains(&"server_status_snapshot"));
        assert!(ids.contains(&"estimate_table_rows"));
        assert!(ids.contains(&"create_database"));
        assert!(ids.contains(&"create_schema"));
        assert!(ids.contains(&"drop_schema"));
        assert!(ids.contains(&"create_user"));
        assert!(ids.contains(&"list_objects"));
        assert!(ids.contains(&"get_object_ddl"));
        assert!(ids.contains(&"list_privileges"));
        assert!(ids.contains(&"list_processes"));
        assert!(ids.contains(&"kill_process"));
    }

    #[test]
    fn drop_schema_declares_its_database_target() {
        let database_type = pg_admin_command_definitions()
            .into_iter()
            .find(|definition| definition.id == "drop_schema")
            .and_then(|definition| {
                definition.input_schema["properties"]["database"]["type"]
                    .as_str()
                    .map(str::to_owned)
            });

        assert_eq!(database_type.as_deref(), Some("string"));
    }

    #[test]
    fn create_database_basic() {
        let input = json!({ "name": "testdb" });
        let sql = build_admin_sql("create_database", &input).unwrap();
        assert_eq!(sql, r#"CREATE DATABASE "testdb""#);
    }

    #[test]
    fn revoke_table_privilege_quotes_each_identifier_and_rejects_wider_privileges() {
        let mut input = json!({
            "username": "report reader",
            "schema": "app.schema",
            "table": "report\"daily",
            "privilege": "select"
        });
        let sql = build_admin_sql("revoke_table_privilege", &input).unwrap();
        assert_eq!(
            sql,
            r#"REVOKE SELECT ON TABLE "app.schema"."report""daily" FROM "report reader""#
        );

        for invalid in ["ALL", "CONNECT", "SELECT;"] {
            input["privilege"] = json!(invalid);
            assert!(build_admin_sql("revoke_table_privilege", &input).is_err());
        }
    }

    #[test]
    fn create_database_with_encoding_and_owner() {
        let input = json!({ "name": "mydb", "encoding": "UTF8", "owner": "admin" });
        let sql = build_admin_sql("create_database", &input).unwrap();
        assert_eq!(
            sql,
            r#"CREATE DATABASE "mydb" ENCODING 'UTF8' OWNER "admin""#
        );
    }

    #[test]
    fn create_database_escapes_quotes() {
        let input = json!({ "name": "test\"db" });
        let sql = build_admin_sql("create_database", &input).unwrap();
        assert_eq!(sql, r#"CREATE DATABASE "test""db""#);
    }

    #[test]
    fn create_schema_basic() {
        let input = json!({ "name": "analytics" });
        let sql = build_admin_sql("create_schema", &input).unwrap();
        assert_eq!(sql, r#"CREATE SCHEMA "analytics""#);
    }

    #[test]
    fn create_schema_with_owner() {
        let input = json!({ "name": "hr", "owner": "hr_admin" });
        let sql = build_admin_sql("create_schema", &input).unwrap();
        assert_eq!(sql, r#"CREATE SCHEMA "hr" AUTHORIZATION "hr_admin""#);
    }

    #[test]
    fn create_user_basic() {
        let input = json!({ "username": "reader" });
        let sql = build_admin_sql("create_user", &input).unwrap();
        assert_eq!(sql, r#"CREATE ROLE "reader" WITH LOGIN"#);
    }

    #[test]
    fn create_user_with_password() {
        let input = json!({ "username": "writer", "password": "s3cret" });
        let sql = build_admin_sql("create_user", &input).unwrap();
        assert_eq!(sql, r#"CREATE ROLE "writer" WITH LOGIN PASSWORD 's3cret'"#);
    }

    #[test]
    fn create_user_escapes_password_quotes() {
        let input = json!({ "username": "u", "password": "it's" });
        let sql = build_admin_sql("create_user", &input).unwrap();
        assert_eq!(sql, r#"CREATE ROLE "u" WITH LOGIN PASSWORD 'it''s'"#);
    }

    #[test]
    fn missing_name_returns_error() {
        let input = json!({});
        assert!(build_admin_sql("create_database", &input).is_err());
        assert!(build_admin_sql("create_schema", &input).is_err());
    }

    #[test]
    fn missing_username_returns_error() {
        let input = json!({});
        assert!(build_admin_sql("create_user", &input).is_err());
    }

    #[test]
    fn drop_database_basic() {
        let input = json!({ "name": "testdb" });
        let sql = build_admin_sql("drop_database", &input).unwrap();
        assert_eq!(sql, r#"DROP DATABASE "testdb""#);
    }

    #[test]
    fn drop_schema_basic() {
        let input = json!({ "name": "analytics" });
        let sql = build_admin_sql("drop_schema", &input).unwrap();
        assert_eq!(sql, r#"DROP SCHEMA "analytics""#);
    }

    #[test]
    fn drop_schema_cascade() {
        let input = json!({ "name": "old_data", "cascade": true });
        let sql = build_admin_sql("drop_schema", &input).unwrap();
        assert_eq!(sql, r#"DROP SCHEMA "old_data" CASCADE"#);
    }

    #[test]
    fn grant_table_privileges_on_all_tables() {
        let input = json!({
            "username": "reader",
            "privileges": ["SELECT", "INSERT"],
        });
        let sql = build_admin_sql("grant_privileges", &input).unwrap();
        assert_eq!(
            sql,
            r#"GRANT SELECT, INSERT ON ALL TABLES IN SCHEMA public TO "reader""#
        );
    }

    #[test]
    fn grant_db_privileges_on_database() {
        let input = json!({
            "username": "admin",
            "database": "mydb",
            "privileges": ["CONNECT", "CREATE"],
        });
        let sql = build_admin_sql("grant_privileges", &input).unwrap();
        assert_eq!(
            sql,
            r#"GRANT CONNECT, CREATE ON DATABASE "mydb" TO "admin""#
        );
    }

    #[test]
    fn grant_mixed_privileges_splits_statements() {
        let input = json!({
            "username": "dev",
            "database": "mydb",
            "privileges": ["CONNECT", "SELECT", "INSERT"],
        });
        let sql = build_admin_sql("grant_privileges", &input).unwrap();
        assert!(sql.contains(r#"GRANT CONNECT ON DATABASE "mydb" TO "dev""#));
        assert!(sql.contains(r#"GRANT SELECT, INSERT ON ALL TABLES IN SCHEMA public TO "dev""#));
    }

    #[test]
    fn grant_with_grant_option() {
        let input = json!({
            "username": "admin",
            "privileges": ["SELECT"],
            "grantOption": true,
        });
        let sql = build_admin_sql("grant_privileges", &input).unwrap();
        assert!(sql.contains("WITH GRANT OPTION"));
    }

    #[test]
    fn unknown_command_returns_error() {
        let input = json!({ "name": "x" });
        assert!(build_admin_sql("some_unknown_cmd", &input).is_err());
    }

    /// 临场联调测试：连真实本地 PG（postgres/postgres），验证进程列表非空 + 状态变量返回。
    #[tokio::test(flavor = "multi_thread", worker_threads = 1)]
    async fn live_process_list_and_status_on_local_pg() {
        let host = std::env::var("PGHOST").unwrap_or_else(|_| "127.0.0.1".into());
        let port = std::env::var("PGPORT")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(5432);
        let user = std::env::var("PGUSER").unwrap_or_else(|_| "postgres".into());
        let pass = std::env::var("PGPASSWORD").unwrap_or_else(|_| "postgres".into());
        let db = std::env::var("PGDATABASE").unwrap_or_else(|_| "postgres".into());
        let opts = sqlx::postgres::PgConnectOptions::new()
            .host(&host)
            .port(port)
            .username(&user)
            .password(&pass)
            .database(&db);
        let pool = match sqlx::postgres::PgPoolOptions::new()
            .max_connections(2)
            .connect_with(opts)
            .await
        {
            Ok(p) => p,
            Err(e) => {
                eprintln!("skip live pg: {e}");
                return;
            }
        };

        let mut conn = match pool.acquire().await {
            Ok(c) => c,
            Err(e) => {
                eprintln!("skip live pg: {e}");
                return;
            }
        };
        let pl = fetch_pg_process_list(&mut conn).await;
        eprintln!("PG list_processes -> {pl:?}");
        let procs = pl.unwrap().data["processes"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert!(!procs.is_empty(), "PG process list EMPTY — bug!");

        let ss = fetch_pg_server_status(&mut conn).await;
        let ss_data = ss.unwrap().data;
        let vars = ss_data["statusVariables"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        eprintln!("PG statusVariables count = {}", vars.len());
        assert!(
            ss_data.get("questionsCounter").is_some(),
            "PG snapshot must expose questionsCounter for trend charts, got {ss_data}"
        );
        assert!(
            ss_data.get("qps").is_some(),
            "PG snapshot must expose qps for dashboard cards, got {ss_data}"
        );
        // 扩展契约：卡片/图表面板依赖的字段应被返回（值依环境而定，仅校验存在）。
        for key in [
            "xactCommitCounter",
            "xactRollbackCounter",
            "blksReadCounter",
            "blksHitCounter",
            "tupFetchedCounter",
            "tupReturnedCounter",
            "tupInsertedCounter",
            "tupUpdatedCounter",
            "tupDeletedCounter",
            "deadlocks",
            "tempFiles",
        ] {
            assert!(
                ss_data.get(key).is_some(),
                "PG snapshot must expose {key} (extended dashboard contract), got {ss_data}"
            );
        }
        pool.close().await;
    }

    /// 临场回归：真实本地 PG 上删除数据库。
    /// 覆盖两种 PG 特有的失败场景：
    ///  1) 删除的库上仍有其它连接（先自动 terminate 再 DROP）；
    ///  2) 删除当前驱动正在连接的库（须先切换池到哨兵库再 DROP）。
    /// 全程通过 `DatabaseDriver` trait，模拟前端右键「删除数据库」调用。
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn live_drop_database_on_local_pg() {
        let driver = PostgresDriver::new();
        let cfg = ConnectionConfig {
            id: "live-drop-test".into(),
            name: "live-drop-test".into(),
            database_type: "postgres".into(),
            host: Some(std::env::var("PGHOST").unwrap_or_else(|_| "127.0.0.1".into())),
            port: Some(
                std::env::var("PGPORT")
                    .ok()
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(5432),
            ),
            username: Some(std::env::var("PGUSER").unwrap_or_else(|_| "postgres".into())),
            password: Some(std::env::var("PGPASSWORD").unwrap_or_else(|_| "postgres".into())),
            database: Some("postgres".into()),
            schema: None,
            ssl_mode: SslMode::Disable,
            connection_timeout: 30,
            max_pool_size: 4,
            ssh_tunnel: None,
            tunnel_kind: None,
            tunnel_id: None,
            http_proxy_tunnel: None,
            websocket_tunnel: None,
            color_tag: None,
            group: None,
            last_connected_at: None,
            server_version: None,
            options: None,
            read_only: false,
            pinned: false,
        };

        let handle = match driver.connect(&cfg).await {
            Ok(h) => h,
            Err(e) => {
                eprintln!("skip live drop db: {e}");
                return;
            }
        };

        let uniq = format!(
            "dz_drop_{:x}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        );
        let drop_me = format!("{uniq}_a");
        let current_open = format!("{uniq}_b");

        let cleanup = async {
            let _ = driver
                .execute_command(&handle, "drop_database", json!({ "name": drop_me }))
                .await;
            let _ = driver
                .execute_command(&handle, "drop_database", json!({ "name": current_open }))
                .await;
        };
        cleanup.await;

        // ---- 场景 1：库上另有连接（驱动当前在 postgres，不占用目标）----
        driver
            .execute_command(&handle, "create_database", json!({ "name": drop_me }))
            .await
            .expect("create first db");

        // 模拟其它会话占用该库。
        let hold = |name: String| {
            let opts = sqlx::postgres::PgConnectOptions::new()
                .host(&std::env::var("PGHOST").unwrap_or_else(|_| "127.0.0.1".into()))
                .port(
                    std::env::var("PGPORT")
                        .ok()
                        .and_then(|s| s.parse().ok())
                        .unwrap_or(5432),
                )
                .username(&std::env::var("PGUSER").unwrap_or_else(|_| "postgres".into()))
                .password(&std::env::var("PGPASSWORD").unwrap_or_else(|_| "postgres".into()))
                .database(&name);
            async move {
                let p = sqlx::postgres::PgPoolOptions::new()
                    .max_connections(1)
                    .connect_with(opts)
                    .await
                    .unwrap();
                let _conn = p.acquire().await.unwrap(); // keep backend attached to the db
                tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
                drop(_conn);
                p.close().await;
            }
        };
        let _held = tokio::spawn(hold(drop_me.clone()));

        // 等持有连接就绪。
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;

        let r1 = driver
            .execute_command(&handle, "drop_database", json!({ "name": drop_me }))
            .await;
        assert!(
            r1.is_ok(),
            "should auto-terminate & drop occupied db, got: {r1:?}"
        );

        // ---- 场景 2：删除驱动当前正连接的库（postgres → 哨兵再删）----
        driver
            .execute_command(&handle, "create_database", json!({ "name": current_open }))
            .await
            .expect("create second db");
        // Bind a *fresh* session onto the database we are about to drop. The
        // driver no longer re-points an existing pool, so this is how a real
        // "connected to the target" situation is reached now.
        driver.disconnect(handle.clone()).await.ok();
        let on_target = ConnectionConfig {
            database: Some(current_open.clone()),
            ..cfg.clone()
        };
        let handle = driver
            .connect(&on_target)
            .await
            .expect("connect onto the db we are about to drop");

        let r2 = driver
            .execute_command(&handle, "drop_database", json!({ "name": current_open }))
            .await;
        assert!(
            r2.is_ok(),
            "should move pool off the current db and drop it, got: {r2:?}"
        );

        driver.disconnect(handle).await.ok();
    }
}

fn quote_ident(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}
