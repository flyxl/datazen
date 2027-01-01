//! Scope normalization and same-endpoint / object-scope admission.
use super::super::{
    objects::SchemaObjectSnapshot,
    types::{
        normalize_dialect, resolve_table_for_dialect, uses_schema_scope, PlanRequirement,
        SchemaDiffPlan,
    },
};
use super::SchemaDiffApiError;
use datazen_driver_api::{ConnectionConfig, ConnectionHandle, DatabaseDriver};

pub fn is_table_missing_error(msg: &str) -> bool {
    let lower = msg.to_ascii_lowercase();
    lower.contains("1146")
        || lower.contains("doesn't exist")
        || lower.contains("does not exist")
        || lower.contains("not found")
}

/// Convert a connection's configured database value to the catalog identifier
/// expected by metadata methods. SQLite stores a file path in the connection
/// config while its single default catalog is named `main`.
pub fn schema_catalog_database<'a>(
    database_type: &str,
    configured_database: Option<&'a str>,
) -> &'a str {
    if normalize_dialect(database_type) == "sqlite" {
        "main"
    } else {
        configured_database.unwrap_or_default()
    }
}

pub fn schema_catalog_scope(
    database_type: &str,
    configured_database: Option<&str>,
) -> Option<String> {
    if normalize_dialect(database_type) == "sqlite" {
        Some("main".into())
    } else {
        configured_database.map(str::to_owned)
    }
}

pub fn resolve_profile_table(dialect: &str, table: &str, schema: Option<&str>) -> String {
    let Some(schema) = schema.map(str::trim).filter(|value| !value.is_empty()) else {
        return resolve_table_for_dialect(dialect, table);
    };
    let relation = table
        .trim()
        .rsplit_once('.')
        .map(|(_, name)| name)
        .unwrap_or_else(|| table.trim());
    format!("{schema}.{relation}")
}

pub fn resolve_reviewed_table_snapshot(
    dialect: &str,
    table: &str,
    database_scope: &str,
    schema_scope: Option<&str>,
) -> (String, String, Option<String>) {
    if uses_schema_scope(dialect) {
        if let Some((schema, relation)) = table.rsplit_once('.') {
            return (
                relation.to_string(),
                database_scope.to_string(),
                Some(schema.to_string()),
            );
        }
    }
    if normalize_dialect(dialect) == "mysql" {
        if let Some((database, relation)) = table.rsplit_once('.') {
            return (relation.to_string(), database.to_string(), None);
        }
    }
    (
        table.to_string(),
        database_scope.to_string(),
        schema_scope.map(str::to_owned),
    )
}

/// Object-only plans do not have the unified planner's SQL Server schema
/// mapper. Keep their source and target objects in the same configured schema
/// so a plan cannot render source-schema DDL or drop a same-named object from
/// another target schema.
pub fn sqlserver_object_scope_requirement(
    source_dialect: &str,
    target_dialect: &str,
    source_schema: Option<&str>,
    target_schema: Option<&str>,
    source: &[SchemaObjectSnapshot],
    target: &[SchemaObjectSnapshot],
) -> Option<PlanRequirement> {
    if source_dialect != "sqlserver" || target_dialect != "sqlserver" {
        return None;
    }

    // SQL Server's driver-level default schema is dbo when no explicit schema
    // is configured. Object snapshots always carry their catalog schema.
    let source_scope = source_schema
        .map(str::trim)
        .filter(|schema| !schema.is_empty())
        .unwrap_or("dbo");
    let target_scope = target_schema
        .map(str::trim)
        .filter(|schema| !schema.is_empty())
        .unwrap_or("dbo");
    let source_matches_scope = source.iter().all(|object| {
        object.schema.as_deref() == Some(source_scope)
            && object
                .target_schema
                .as_deref()
                .is_none_or(|schema| schema == source_scope)
    });
    let target_matches_scope = target.iter().all(|object| {
        object.schema.as_deref() == Some(target_scope)
            && object
                .target_schema
                .as_deref()
                .is_none_or(|schema| schema == target_scope)
    });

    if source_scope == target_scope && source_matches_scope && target_matches_scope {
        return None;
    }

    Some(PlanRequirement::Unsupported {
        operation: "sqlserver-object-schema-scope".into(),
        reason: format!(
            "SQL Server object-only plans cannot rewrite object definitions across schemas. Source and target objects must both match the same configured schema; source scope is `{source_scope}`, target scope is `{target_scope}`."
        ),
    })
}

pub fn apply_sqlserver_object_scope_gate(
    plan: &mut SchemaDiffPlan,
    source_dialect: &str,
    target_dialect: &str,
    source_schema: Option<&str>,
    target_schema: Option<&str>,
    source: &[SchemaObjectSnapshot],
    target: &[SchemaObjectSnapshot],
) {
    if let Some(requirement) = sqlserver_object_scope_requirement(
        source_dialect,
        target_dialect,
        source_schema,
        target_schema,
        source,
        target,
    ) {
        plan.requirements.push(requirement);
        plan.statements.clear();
    }
}

pub async fn ensure_distinct_schema_scope(
    source_driver: &dyn DatabaseDriver,
    source_handle: &ConnectionHandle,
    source_config: &ConnectionConfig,
    target_driver: &dyn DatabaseDriver,
    target_handle: &ConnectionHandle,
    target_config: &ConnectionConfig,
    source_schema_scope: Option<&str>,
    target_schema_scope: Option<&str>,
) -> Result<(), SchemaDiffApiError> {
    let source_identity = source_driver
        .physical_database_identity(
            source_handle,
            source_config.database.as_deref().unwrap_or_default(),
        )
        .await
        .ok()
        .flatten();
    let target_identity = target_driver
        .physical_database_identity(
            target_handle,
            target_config.database.as_deref().unwrap_or_default(),
        )
        .await
        .ok()
        .flatten();
    let is_sqlserver = normalize_dialect(&source_config.database_type) == "sqlserver"
        && normalize_dialect(&target_config.database_type) == "sqlserver";
    let same_physical_database = matches!(
        (source_identity.as_deref(), target_identity.as_deref()),
        (Some(source), Some(target)) if source == target
    );
    let source_schema = source_schema_scope
        .and_then(|schema| (!schema.trim().is_empty()).then_some(schema))
        .or_else(|| {
            source_config
                .schema
                .as_deref()
                .filter(|schema| !schema.trim().is_empty())
        });
    let target_schema = target_schema_scope
        .and_then(|schema| (!schema.trim().is_empty()).then_some(schema))
        .or_else(|| {
            target_config
                .schema
                .as_deref()
                .filter(|schema| !schema.trim().is_empty())
        });
    let (source_schema_identity, target_schema_identity) = if is_sqlserver && same_physical_database
    {
        let source_schema_identity = match source_schema {
            Some(schema) => source_driver
                .schema_scope_identity(
                    source_handle,
                    source_config.database.as_deref().unwrap_or_default(),
                    schema,
                )
                .await
                .ok()
                .flatten(),
            None => None,
        };
        let target_schema_identity = match target_schema {
            Some(schema) => target_driver
                .schema_scope_identity(
                    target_handle,
                    target_config.database.as_deref().unwrap_or_default(),
                    schema,
                )
                .await
                .ok()
                .flatten(),
            None => None,
        };
        (source_schema_identity, target_schema_identity)
    } else {
        (None, None)
    };

    match super::super::reviewed::physical_database_scope(
        source_config,
        target_config,
        source_identity.as_deref(),
        target_identity.as_deref(),
        source_schema_scope,
        target_schema_scope,
        source_schema_identity.as_deref(),
        target_schema_identity.as_deref(),
    ) {
        super::super::reviewed::PhysicalDatabaseScope::Same => Err(SchemaDiffApiError::Validation(
            "Source and target must identify different database scopes".into(),
        )),
        super::super::reviewed::PhysicalDatabaseScope::Different => Ok(()),
        super::super::reviewed::PhysicalDatabaseScope::Unknown => {
            Err(SchemaDiffApiError::Validation(
                "Cannot verify that source and target are different database scopes; the driver must provide physical database identity".into(),
            ))
        }
    }
}
