//! SqliteSchemaObjectSql dialect SQL for the shared schema-object commands.
//!
//! The `list_objects` / `get_object_ddl` / `list_privileges` commands are
//! implemented once in the driver API; the SQL is dialect knowledge and
//! therefore lives here, next to the driver that runs it.

use datazen_driver_api::schema_object_sql::{ObjectDdlRequest, SchemaObjectSql};
use datazen_driver_api::schema_objects::{quote_ident, sql_string, ObjectKind};

use crate::sqlite::SqliteDriver;

/// SqliteSchemaObjectSql's dialect SQL provider.
pub struct SqliteSchemaObjectSql;

impl SchemaObjectSql for SqliteSchemaObjectSql {
    fn supports_cross_database_objects(&self) -> bool {
        true
    }

    fn list_objects_sql(&self, kind: ObjectKind) -> Option<String> {
        match kind {
            ObjectKind::View => Some(
                "SELECT NULL AS schema, name FROM sqlite_master \
             WHERE type = 'view' ORDER BY name"
                    .into(),
            ),
            ObjectKind::Trigger => self.list_objects_sql_for_database(kind, None),
            _ => None,
        }
    }

    fn list_objects_sql_for_database(
        &self,
        kind: ObjectKind,
        database: Option<&str>,
    ) -> Option<String> {
        if kind != ObjectKind::Trigger {
            return self.list_objects_sql(kind);
        }
        let catalog = schema_catalog(database);
        Some(format!(
            "SELECT NULL AS schema, name, NULL AS target_schema, tbl_name AS target_name \
             FROM {catalog} WHERE type = 'trigger' ORDER BY name"
        ))
    }

    fn ddl_schema_scope<'a>(
        &self,
        schema: Option<&'a str>,
        database: Option<&'a str>,
    ) -> Option<&'a str> {
        database.or(schema)
    }

    fn object_ddl_sql(&self, request: &ObjectDdlRequest<'_>) -> Option<String> {
        let ObjectDdlRequest {
            kind,
            name,
            schema,
            target_name,
            ..
        } = *request;
        match kind {
        ObjectKind::Table => Some(format!(
            "SELECT sql AS ddl FROM sqlite_master WHERE type = 'table' AND name = {}",
            sql_string(name),
        )),
        ObjectKind::View => Some(format!(
            "WITH view_source AS ( \
             SELECT sql, instr(lower(replace(replace(replace(sql, char(13), ' '), char(10), ' '), char(9), ' ')), ' as ') AS as_marker \
             FROM sqlite_master WHERE type = 'view' AND name = {} \
             ) \
             SELECT trim(substr(sql, as_marker + 3 \
                 + length(substr(sql, as_marker + 3)) \
                 - length(ltrim(substr(sql, as_marker + 3), char(9) || char(10) || char(13) || ' '))), \
                 char(9) || char(10) || char(13) || ' ') AS ddl \
             FROM view_source",
            sql_string(name),
        )),
            ObjectKind::Trigger => {
                let catalog = schema_catalog(schema);
                let name = sql_string(name);
                let mut sql = format!(
                    "SELECT sql AS ddl FROM {catalog} WHERE type = 'trigger' AND name = {name}"
                );
                if let Some(target) = target_name {
                    sql.push_str(" AND tbl_name = ");
                    sql.push_str(&sql_string(target));
                }
                Some(sql)
            }
            _ => None,
        }
    }

    fn view_definition_sql(&self, request: &ObjectDdlRequest<'_>) -> Option<String> {
        let catalog = schema_catalog(request.schema);
        let name = sql_string(request.name);
        Some(format!("SELECT sql AS ddl FROM {catalog} WHERE type = 'view' AND name = {name}"))
    }

    fn list_privileges_sql(&self) -> Option<String> {
        None
    }
}

fn schema_catalog(database: Option<&str>) -> String {
    let database = SqliteDriver::effective_database(database.unwrap_or_default());
    format!("{}.sqlite_master", quote_ident("sqlite", database))
}
