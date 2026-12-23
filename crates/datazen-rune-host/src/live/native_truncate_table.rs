//! Exact live-table boundary for Native Navigator truncation.

use super::{LiveSession, QueuedSqlAdmission};
use datazen_driver_api::{
    check_command_access, validate_command_input, CommandAccessLevel, ConnectionHandle,
    DatabaseDriver, DriverCategory, TableInfo, TableType,
};
use datazen_ui_api::NativeStructureTarget;
use serde_json::{Map, Value};
use std::sync::{Arc, Mutex};

pub(super) const UNAVAILABLE: &str = "Table truncation is unavailable for this connection.";
const CHANGED: &str = "The selected table or connection changed. Reopen the menu and try again.";
const READ_ONLY: &str = "This connection is read-only.";
const FAILED: &str =
    "The table could not be truncated. Check the connection and table permissions.";

fn protected_schema(schema: &str) -> bool {
    schema.starts_with("pg_") || schema == "information_schema"
}

fn admission_matches(admission: &QueuedSqlAdmission, session: &LiveSession) -> bool {
    match admission {
        QueuedSqlAdmission::Legacy => true,
        QueuedSqlAdmission::Unavailable => false,
        QueuedSqlAdmission::ExactSql(expected) => {
            &QueuedSqlAdmission::snapshot(session) == expected
        }
        QueuedSqlAdmission::ExactAsk {
            owner,
            default_database,
        } => {
            QueuedSqlAdmission::snapshot(session).as_ref() == Some(owner)
                && session.database.as_ref() == Some(default_database)
        }
    }
}

fn command(
    live: &Mutex<LiveSession>,
    target: &NativeStructureTarget,
    admission: Option<&QueuedSqlAdmission>,
) -> Result<(Arc<dyn DatabaseDriver>, ConnectionHandle), &'static str> {
    let session = live.lock().map_err(|_| UNAVAILABLE)?;
    if admission.is_some_and(|admission| !admission_matches(admission, &session)) {
        return Err(CHANGED);
    }
    let driver = session.driver.as_ref().ok_or(UNAVAILABLE)?;
    if session.kv.is_some() || driver.driver_category() != DriverCategory::Sql {
        return Err(UNAVAILABLE);
    }
    if session.read_only {
        return Err(READ_ONLY);
    }
    if !session.is_open()
        || target.connection.trim().is_empty()
        || target.database.trim().is_empty()
        || target.schema.trim().is_empty()
        || target.table.trim().is_empty()
        || protected_schema(&target.schema)
        || session.generation != target.session
        || session.connection.as_deref() != Some(target.connection.as_str())
        || !session
            .dashboard_databases
            .iter()
            .any(|name| name == &target.database)
    {
        return Err(CHANGED);
    }
    let allowed_target = datazen_ui_api::NativeQueryDatabase {
        connection_id: target.connection.clone(),
        database: target.database.clone(),
    };
    let allowed = session.allows_query_database(&allowed_target)
        || (session.query_databases.is_none()
            && session.database.as_deref() == Some(target.database.as_str()));
    if !allowed {
        return Err(CHANGED);
    }
    let relation = session
        .table_targets
        .export_relation(
            &target.database,
            &datazen_ui_api::native_batch_export::Relation {
                schema: target.schema.clone(),
                name: target.table.clone(),
            },
        )
        .ok_or(CHANGED)?;
    if relation.physical_schema.as_deref() != Some(target.schema.as_str())
        || relation.is_system_table
        || relation.is_view
    {
        return Err(CHANGED);
    }
    let definition = driver
        .command_definitions()
        .into_iter()
        .find(|definition| {
            definition.id == "execute" && definition.metadata.ui && !definition.metadata.deprecated
        })
        .ok_or(UNAVAILABLE)?;
    check_command_access(&definition, CommandAccessLevel::HighRisk).map_err(|_| UNAVAILABLE)?;
    Ok((Arc::clone(driver), session.handle.clone().ok_or(CHANGED)?))
}

pub(super) fn available(live: &Mutex<LiveSession>, target: &NativeStructureTarget) -> bool {
    command(live, target, None).is_ok()
}

fn fresh_table_matches(table: &TableInfo, schema: &str) -> bool {
    table.schema.as_deref() == Some(schema) && matches!(&table.table_type, TableType::Table)
}

fn sql(
    family: &str,
    quote_ident: impl Fn(&str) -> String,
    target: &NativeStructureTarget,
) -> String {
    let qualified = format!(
        "{}.{}",
        quote_ident(&target.schema),
        quote_ident(&target.table)
    );
    if family.eq_ignore_ascii_case("sqlite") {
        format!("DELETE FROM {qualified}")
    } else {
        format!("TRUNCATE TABLE {qualified}")
    }
}

pub(super) async fn execute(
    live: &Mutex<LiveSession>,
    admission: &QueuedSqlAdmission,
    target: &NativeStructureTarget,
) -> Result<(), String> {
    let (driver, handle) = command(live, target, Some(admission)).map_err(str::to_owned)?;
    let tables = driver
        .get_tables(&handle, &target.database, Some(&target.schema))
        .await
        .map_err(|_| FAILED)?;
    let mut matches = tables
        .iter()
        .filter(|table| table.name == target.table && fresh_table_matches(table, &target.schema));
    let Some(_) = matches.next() else {
        return Err(CHANGED.into());
    };
    if matches.next().is_some() {
        return Err(CHANGED.into());
    }

    let definition = driver
        .command_definitions()
        .into_iter()
        .find(|definition| {
            definition.id == "execute" && definition.metadata.ui && !definition.metadata.deprecated
        })
        .ok_or_else(|| UNAVAILABLE.to_owned())?;
    check_command_access(&definition, CommandAccessLevel::HighRisk)
        .map_err(|_| UNAVAILABLE.to_owned())?;
    let family = driver.sync_family();
    let input = Value::Object(Map::from_iter([
        (
            "sql".to_owned(),
            Value::String(sql(&family, |name| driver.quote_ident(name), target)),
        ),
        (
            "database".to_owned(),
            Value::String(target.database.clone()),
        ),
        ("schema".to_owned(), Value::String(target.schema.clone())),
    ]));
    validate_command_input(&definition, &input).map_err(|_| UNAVAILABLE.to_owned())?;
    driver
        .execute_command(&handle, "execute", input)
        .await
        .map(|_| ())
        .map_err(|_| FAILED.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target() -> NativeStructureTarget {
        NativeStructureTarget {
            connection: "conn".into(),
            session: 4,
            database: "db".into(),
            schema: "public".into(),
            table: "orders".into(),
        }
    }

    #[test]
    fn truncate_sql_uses_qualified_driver_quoted_names_and_sqlite_delete() {
        let quoted = |name: &str| format!("\"{}\"", name.replace('"', "\"\""));
        assert_eq!(
            sql("postgresql", quoted, &target()),
            "TRUNCATE TABLE \"public\".\"orders\""
        );
        assert_eq!(
            sql("sqlite", quoted, &target()),
            "DELETE FROM \"public\".\"orders\""
        );
    }

    #[test]
    fn fresh_table_check_rejects_views_and_other_schemas() {
        let table = |table_type, schema: &str| TableInfo {
            name: "orders".into(),
            schema: Some(schema.into()),
            table_type,
            row_count: None,
        };
        assert!(fresh_table_matches(
            &table(TableType::Table, "public"),
            "public"
        ));
        assert!(!fresh_table_matches(
            &table(TableType::View, "public"),
            "public"
        ));
        assert!(!fresh_table_matches(
            &table(TableType::Table, "other"),
            "public"
        ));
    }
}
