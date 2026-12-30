//! Session, relation identity and command checks shared by destructive navigator actions.
use super::{
    sql_jobs::{SqlAction, READ_ONLY},
    LiveSession, QueuedSqlAdmission,
};
use datazen_driver_api::{
    check_command_access, validate_command_input, CommandAccessLevel, ConnectionHandle,
    DatabaseDriver, DriverCommandDefinition, TableInfo, TableType,
};
use datazen_ui_api::{NativeRelationKind, NativeStructureTarget};
use std::sync::{Arc, Mutex};

pub(super) const DROP_UNAVAILABLE: &str = "Relation deletion is unavailable for this connection.";
pub(super) const TRUNCATE_UNAVAILABLE: &str =
    "Table truncation is unavailable for this connection.";

#[derive(Clone, Copy)]
pub(super) enum RelationAction {
    Drop(NativeRelationKind),
    Truncate,
}

impl RelationAction {
    fn access(self) -> SqlAction {
        match self {
            Self::Drop(_) => SqlAction {
                unavailable: DROP_UNAVAILABLE,
                changed:
                    "The selected relation or connection changed. Reopen the menu and try again.",
            },
            Self::Truncate => SqlAction {
                unavailable: TRUNCATE_UNAVAILABLE,
                changed: "The selected table or connection changed. Reopen the menu and try again.",
            },
        }
    }

    fn execute_definition(
        self,
        driver: &dyn DatabaseDriver,
    ) -> Result<DriverCommandDefinition, &'static str> {
        let unavailable = self.access().unavailable;
        let definition = driver
            .command_definitions()
            .into_iter()
            .find(|d| d.id == "execute" && d.metadata.ui && !d.metadata.deprecated)
            .ok_or(unavailable)?;
        check_command_access(&definition, CommandAccessLevel::HighRisk).map_err(|_| unavailable)?;
        Ok(definition)
    }

    fn command(
        self,
        live: &Mutex<LiveSession>,
        target: &NativeStructureTarget,
        admission: Option<&QueuedSqlAdmission>,
    ) -> Result<(Arc<dyn DatabaseDriver>, ConnectionHandle), &'static str> {
        let access = self.access();
        let session = live.lock().map_err(|_| access.unavailable)?;
        let driver = access.driver(&session, admission)?;
        if session.read_only {
            return Err(READ_ONLY);
        }
        if !session.is_open()
            || target.connection.trim().is_empty()
            || target.database.trim().is_empty()
            || target.schema.trim().is_empty()
            || target.table.trim().is_empty()
            || datazen_ui_api::protected_schema(&target.schema)
            || session.generation != target.session
            || session.connection.as_deref() != Some(target.connection.as_str())
            || !session
                .dashboard_databases
                .iter()
                .any(|name| name == &target.database)
        {
            return Err(access.changed);
        }
        let allowed_target = datazen_ui_api::NativeQueryDatabase {
            connection_id: target.connection.clone(),
            database: target.database.clone(),
        };
        let allowed = session.allows_query_database(&allowed_target)
            || (session.query_databases.is_none()
                && session.database.as_deref() == Some(target.database.as_str()));
        if !allowed {
            return Err(access.changed);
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
            .ok_or(access.changed)?;

        let kind = match self {
            Self::Drop(kind) => kind,
            Self::Truncate => NativeRelationKind::Table,
        };
        if relation.physical_schema.as_deref() != Some(target.schema.as_str())
            || !kind_is_supported(kind, relation)
        {
            return Err(access.changed);
        }
        if matches!(self, Self::Truncate) {
            self.execute_definition(driver.as_ref())?;
        }
        Ok((
            Arc::clone(driver),
            session.handle.clone().ok_or(access.changed)?,
        ))
    }

    pub(super) fn available(
        self,
        live: &Mutex<LiveSession>,
        target: &NativeStructureTarget,
    ) -> bool {
        self.command(live, target, None).is_ok()
    }

    pub(super) async fn execute(
        self,
        live: &Mutex<LiveSession>,
        admission: &QueuedSqlAdmission,
        target: &NativeStructureTarget,
    ) -> Result<(), String> {
        let access = self.access();
        let failed = match self {
            Self::Drop(_) => {
                "The relation could not be dropped. Check the connection and relation permissions."
            }
            Self::Truncate => {
                "The table could not be truncated. Check the connection and table permissions."
            }
        };
        let (driver, handle) = self.command(live, target, Some(admission))?;
        let tables = driver
            .get_tables(&handle, &target.database, Some(&target.schema))
            .await
            .map_err(|_| failed)?;
        let mut matches = tables.iter().filter(|table| table.name == target.table);
        // Drop requires a unique name before comparing kind. Truncate checks
        // uniqueness only among physical tables in the requested schema.
        let valid = match self {
            Self::Drop(kind) => {
                matches
                    .next()
                    .is_some_and(|table| fresh_kind_matches(kind, table, &target.schema))
                    && matches.next().is_none()
            }
            Self::Truncate => {
                matches
                    .filter(|table| fresh_table_matches(table, &target.schema))
                    .take(2)
                    .count()
                    == 1
            }
        };
        if !valid {
            return Err(access.changed.into());
        }

        let definition = self.execute_definition(driver.as_ref())?;
        let statement = match self {
            Self::Drop(kind) => sql(|name| driver.quote_ident(name), target, kind),
            Self::Truncate => driver.truncate_table_sql(&target.schema, &target.table),
        };
        let input = serde_json::json!({
            "sql": statement,
            "database": target.database,
            "schema": target.schema,
        });
        validate_command_input(&definition, &input).map_err(|_| access.unavailable)?;
        driver
            .execute_command(&handle, "execute", input)
            .await
            .map(|_| ())
            .map_err(|_| failed.to_owned())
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

fn fresh_table_matches(table: &TableInfo, schema: &str) -> bool {
    table.schema.as_deref() == Some(schema) && matches!(&table.table_type, TableType::Table)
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

#[cfg(test)]
mod truncate_tests {
    use super::*;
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
