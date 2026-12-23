//! Live, exact-target boundary for Native Navigator relation deletion.

use super::{LiveSession, QueuedSqlAdmission};
use datazen_driver_api::{
    check_command_access, validate_command_input, CommandAccessLevel, ConnectionHandle,
    DatabaseDriver, DriverCategory, TableInfo, TableType,
};
use datazen_ui_api::{NativeRelationKind, NativeStructureTarget};
use serde_json::{Map, Value};
use std::sync::{Arc, Mutex};

pub(super) const UNAVAILABLE: &str = "Relation deletion is unavailable for this connection.";
const CHANGED: &str = "The selected relation or connection changed. Reopen the menu and try again.";
const READ_ONLY: &str = "This connection is read-only.";
const FAILED: &str =
    "The relation could not be dropped. Check the connection and relation permissions.";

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

fn kind_is_supported(
    kind: NativeRelationKind,
    relation: &super::live_table_targets::ExportRelation,
) -> bool {
    !relation.is_system_table
        && match kind {
            NativeRelationKind::Table => !relation.is_view,
            NativeRelationKind::View => relation.is_view && !relation.is_materialized_view,
            NativeRelationKind::MaterializedView => relation.is_materialized_view,
        }
}

fn command(
    live: &Mutex<LiveSession>,
    target: &NativeStructureTarget,
    kind: NativeRelationKind,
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
        || !kind_is_supported(kind, relation)
    {
        return Err(CHANGED);
    }
    Ok((Arc::clone(driver), session.handle.clone().ok_or(CHANGED)?))
}

pub(super) fn available(
    live: &Mutex<LiveSession>,
    target: &NativeStructureTarget,
    kind: NativeRelationKind,
) -> bool {
    command(live, target, kind, None).is_ok()
}

fn fresh_kind_matches(kind: NativeRelationKind, table: &TableInfo, schema: &str) -> bool {
    if table.schema.as_deref() != Some(schema) {
        return false;
    }
    match (&table.table_type, kind) {
        (TableType::Table, NativeRelationKind::Table) => true,
        (TableType::View, NativeRelationKind::View) => true,
        (TableType::MaterializedView, NativeRelationKind::MaterializedView) => true,
        _ => false,
    }
}

fn sql(
    quote_ident: impl Fn(&str) -> String,
    target: &NativeStructureTarget,
    kind: NativeRelationKind,
) -> String {
    let object = match kind {
        NativeRelationKind::Table => "TABLE",
        NativeRelationKind::View => "VIEW",
        NativeRelationKind::MaterializedView => "MATERIALIZED VIEW",
    };
    format!(
        "DROP {object} {}.{}",
        quote_ident(&target.schema),
        quote_ident(&target.table),
    )
}

pub(super) async fn execute(
    live: &Mutex<LiveSession>,
    admission: &QueuedSqlAdmission,
    target: &NativeStructureTarget,
    kind: NativeRelationKind,
) -> Result<(), String> {
    let (driver, handle) = command(live, target, kind, Some(admission)).map_err(str::to_owned)?;
    let tables = driver
        .get_tables(&handle, &target.database, Some(&target.schema))
        .await
        .map_err(|_| FAILED)?;
    let mut matches = tables.iter().filter(|table| table.name == target.table);
    let Some(table) = matches.next() else {
        return Err(CHANGED.into());
    };
    if matches.next().is_some() || !fresh_kind_matches(kind, table, &target.schema) {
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
    let input = Value::Object(Map::from_iter([
        (
            "sql".to_owned(),
            Value::String(sql(|name| driver.quote_ident(name), target, kind)),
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
    use super::{fresh_kind_matches, sql};
    use datazen_driver_api::{TableInfo, TableType};
    use datazen_ui_api::{NativeRelationKind, NativeStructureTarget};

    fn table(table_type: TableType) -> TableInfo {
        TableInfo {
            name: "events".into(),
            schema: Some("archive".into()),
            table_type,
            row_count: None,
        }
    }

    #[test]
    fn fresh_catalog_kind_must_match_before_deletion() {
        assert!(fresh_kind_matches(
            NativeRelationKind::Table,
            &table(TableType::Table),
            "archive"
        ));
        assert!(fresh_kind_matches(
            NativeRelationKind::View,
            &table(TableType::View),
            "archive"
        ));
        assert!(fresh_kind_matches(
            NativeRelationKind::MaterializedView,
            &table(TableType::MaterializedView),
            "archive"
        ));
        assert!(!fresh_kind_matches(
            NativeRelationKind::View,
            &table(TableType::MaterializedView),
            "archive"
        ));
        assert!(!fresh_kind_matches(
            NativeRelationKind::Table,
            &table(TableType::View),
            "archive"
        ));
        assert!(!fresh_kind_matches(
            NativeRelationKind::Table,
            &table(TableType::SystemTable),
            "archive"
        ));
    }

    #[test]
    fn table_and_view_sql_quote_exact_schema_and_relation_names() {
        let quote = |name: &str| format!("\"{}\"", name.replace('"', "\"\""));
        let target = NativeStructureTarget {
            connection: "connection".into(),
            session: 4,
            database: "db".into(),
            schema: "odd\"schema".into(),
            table: "odd\"table".into(),
        };
        assert_eq!(
            sql(quote, &target, NativeRelationKind::Table),
            "DROP TABLE \"odd\"\"schema\".\"odd\"\"table\""
        );
        assert_eq!(
            sql(quote, &target, NativeRelationKind::View),
            "DROP VIEW \"odd\"\"schema\".\"odd\"\"table\""
        );
        assert_eq!(
            sql(quote, &target, NativeRelationKind::MaterializedView),
            "DROP MATERIALIZED VIEW \"odd\"\"schema\".\"odd\"\"table\""
        );
    }
}
