//! Table identities, target schema snapshots and complete dependency catalogs.
use super::super::{
    object_selection::table_identities_from_catalog,
    types::{normalize_dialect, uses_schema_scope, SchemaDiffPlan},
};
use super::{
    is_table_missing_error, resolve_reviewed_table_snapshot, schema_catalog_database,
    SchemaDiffApiError, SchemaDiffEndpoint,
};
use datazen_driver_api::{
    CatalogReader, ConnectionHandle, DatabaseDriver, LegacyCatalogReader, TableSchema,
};
use std::collections::{BTreeMap, HashSet};

fn dependency_relation_identity(dialect: &str, table: &str, schema_scope: Option<&str>) -> String {
    let table = table.trim();
    if uses_schema_scope(dialect) && !table.contains('.') {
        if let Some(schema) = schema_scope.filter(|value| !value.trim().is_empty()) {
            return format!("{}.{}", schema.trim(), table);
        }
    }
    table.to_string()
}

pub fn has_table_drop_statement(plan: &SchemaDiffPlan) -> bool {
    plan.statements.iter().any(|statement| {
        statement
            .summary
            .trim_start()
            .to_ascii_uppercase()
            .starts_with("DROP TABLE")
    })
}

pub fn validate_target_dependency_catalog(
    reviewed: &[(String, TableSchema)],
    current: &[(String, TableSchema)],
) -> Result<(), String> {
    fn catalog_map<'a>(
        snapshots: &'a [(String, TableSchema)],
    ) -> Result<BTreeMap<&'a str, &'a TableSchema>, String> {
        let mut catalog = BTreeMap::new();
        for (identity, snapshot) in snapshots {
            if catalog.insert(identity.as_str(), snapshot).is_some() {
                return Err(format!(
                    "Target dependency catalog contains duplicate relation identity `{identity}`"
                ));
            }
        }
        Ok(catalog)
    }

    let reviewed = catalog_map(reviewed)?;
    let current = catalog_map(current)?;
    if reviewed.len() != current.len()
        || reviewed
            .keys()
            .any(|identity| !current.contains_key(identity))
    {
        let added = current
            .keys()
            .filter(|identity| !reviewed.contains_key(**identity))
            .copied()
            .collect::<Vec<_>>();
        let removed = reviewed
            .keys()
            .filter(|identity| !current.contains_key(*identity))
            .copied()
            .collect::<Vec<_>>();
        return Err(format!(
            "Target dependency catalog changed after review (new relations: [{}]; removed relations: [{}]); compare again before dropping tables",
            added.join(", "),
            removed.join(", ")
        ));
    }

    for (identity, reviewed_snapshot) in reviewed {
        let current_snapshot = current
            .get(identity)
            .ok_or_else(|| format!("Target relation `{identity}` disappeared after review"))?;
        super::super::reviewed::validate_snapshot(identity, reviewed_snapshot, current_snapshot)?;
    }
    Ok(())
}

pub async fn fetch_target_table_schema(
    driver: &dyn DatabaseDriver,
    handle: &ConnectionHandle,
    table: &str,
    database: &str,
    schema: Option<&str>,
) -> Result<TableSchema, SchemaDiffApiError> {
    let database = schema_catalog_database(&driver.driver_type(), Some(database));
    read_catalog_schema(driver, handle, table, database, schema, Some(table)).await
}

async fn read_catalog_schema(
    driver: &dyn DatabaseDriver,
    handle: &ConnectionHandle,
    relation: &str,
    database: &str,
    schema: Option<&str>,
    missing_name: Option<&str>,
) -> Result<TableSchema, SchemaDiffApiError> {
    match LegacyCatalogReader::new(driver)
        .get_table_schema(handle, relation, database, schema)
        .await
    {
        Ok(schema) => Ok(schema),
        Err(error) => match missing_name {
            Some(table) if is_table_missing_error(&error.to_string()) => {
                tracing::info!(%table, "target table does not exist, treating as empty schema");
                Ok(TableSchema {
                    table_name: table.to_owned(),
                    columns: Vec::new(),
                    primary_keys: Vec::new(),
                    indexes: Vec::new(),
                    foreign_keys: Vec::new(),
                    check_constraints: Vec::new(),
                    table_options: datazen_driver_api::TableOptions::default(),
                })
            }
            // Preserve the original optional-target vs mandatory-read error mapping.
            Some(_) => Err(SchemaDiffApiError::Driver(error)),
            None => Err(error.into()),
        },
    }
}

/// A reviewed plan key is a DDL identity; catalog reads receive the raw
/// relation and its namespace separately, just as review revalidation does.
/// Only the paired target may use the existing missing-table sentinel.
pub(super) async fn read_plan_table_schema(
    endpoint: &SchemaDiffEndpoint,
    plan_name: &str,
    schema_scope: Option<&str>,
    allow_missing_target: bool,
) -> Result<TableSchema, SchemaDiffApiError> {
    let config = &endpoint.config;
    let database = config.database.as_deref().unwrap_or_default();
    let resolved = plan_catalog_lookup(&config.database_type, plan_name, database, schema_scope)?;
    let (relation, database, schema) = resolved.as_ref().map_or(
        (plan_name, database, schema_scope),
        |(relation, database, schema)| (relation.as_str(), database.as_str(), schema.as_deref()),
    );
    let driver = endpoint.driver.as_ref();
    let database = if allow_missing_target {
        schema_catalog_database(&driver.driver_type(), Some(database))
    } else {
        schema_catalog_database(&config.database_type, Some(database))
    };
    read_catalog_schema(
        driver,
        &endpoint.handle,
        relation,
        database,
        schema,
        allow_missing_target.then_some(plan_name),
    )
    .await
}

pub(super) fn plan_catalog_lookup(
    dialect: &str,
    plan_name: &str,
    database: &str,
    schema_scope: Option<&str>,
) -> Result<Option<(String, String, Option<String>)>, SchemaDiffApiError> {
    if !uses_schema_scope(dialect) {
        return Ok(None);
    }
    let resolved = resolve_reviewed_table_snapshot(dialect, plan_name, database, schema_scope);
    // Never let a legacy qualified name silently select another schema
    // when the connection/request has an explicit authoritative scope.
    if schema_scope
        .map(str::trim)
        .filter(|scope| !scope.is_empty())
        .is_some_and(|scope| resolved.2.as_deref() != Some(scope))
    {
        return Err(SchemaDiffApiError::Validation(
            "The selected table is outside the reviewed schema scope.".into(),
        ));
    }
    Ok(Some(resolved))
}

pub async fn fetch_target_table_dependency_catalog(
    driver: &dyn DatabaseDriver,
    handle: &ConnectionHandle,
    database: &str,
    dialect: &str,
    schema_scope: Option<&str>,
    selected_snapshots: &[(String, TableSchema)],
) -> Result<Vec<(String, TableSchema)>, SchemaDiffApiError> {
    const CATALOG_READ_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);
    let started_at = std::time::Instant::now();
    let metadata_database = schema_catalog_database(dialect, Some(database));
    // 目录读取走窄契约；外键可见性检查仍是驱动专属规则。
    let catalog = LegacyCatalogReader::new(driver);
    let (snapshots, table_count) = tokio::time::timeout(CATALOG_READ_TIMEOUT, async {
        let databases = if normalize_dialect(dialect) == "mysql" {
            if !driver
                .has_complete_foreign_key_catalog_visibility(handle)
                .await
                .map_err(SchemaDiffApiError::Driver)?
            {
                return Err(SchemaDiffApiError::Validation(
                    "MySQL target-only table drops require direct global SELECT or ALL PRIVILEGES on *.* with no partial REVOKE so every database dependency can be inspected; use a suitably privileged connection and retry.".into(),
                ));
            }
            let databases = catalog
                .get_databases(handle)
                .await
                .map_err(SchemaDiffApiError::Driver)?;
            if !databases.iter().any(|candidate| candidate == database) {
                return Err(SchemaDiffApiError::Validation(
                    "MySQL reported an incomplete database list despite global metadata visibility; target-only table drops are blocked.".into(),
                ));
            }
            databases
        } else {
            vec![metadata_database.to_string()]
        };
        // This must be a catalog read, not a union with individually fetched
        // selected tables: adding selected snapshots here could make an
        // incomplete catalog look complete and hide an inbound FK dependent.
        let mut snapshots = Vec::new();
        let mut seen = HashSet::new();
        let mut table_count = 0usize;

        for catalog_database in databases {
            let tables = catalog
                .get_tables(handle, &catalog_database, None)
                .await
                .map_err(SchemaDiffApiError::Driver)?;
            table_count += tables
                .iter()
                .filter(|table| matches!(&table.table_type, datazen_driver_api::TableType::Table))
                .count();
            for table in tables {
                if !matches!(&table.table_type, datazen_driver_api::TableType::Table) {
                    continue;
                }
                let relation = table
                    .schema
                    .as_deref()
                    .filter(|schema| !schema.is_empty())
                    .map(|schema| format!("{schema}.{}", table.name))
                    .unwrap_or_else(|| table.name.clone());
                let table_identity = if normalize_dialect(dialect) == "mysql"
                    && catalog_database != database
                {
                    format!("{catalog_database}.{relation}")
                } else {
                    relation
                };
                let table_identity =
                    dependency_relation_identity(dialect, &table_identity, schema_scope);
                if !seen.insert(table_identity.clone()) {
                    continue;
                }
                let mut schema = fetch_target_table_schema(
                    driver,
                    handle,
                    &table.name,
                    &catalog_database,
                    table.schema.as_deref(),
                )
                .await?;
                if normalize_dialect(dialect) == "mysql" {
                    for foreign_key in &mut schema.foreign_keys {
                        if let Some((referenced_database, referenced_table)) =
                            foreign_key.referenced_table.split_once('.')
                        {
                            if referenced_database == database {
                                foreign_key.referenced_table = referenced_table.to_string();
                            }
                        }
                    }
                }
                snapshots.push((table_identity, schema));
            }
        }
        for (selected_table, _) in selected_snapshots {
            let mut selected_identity =
                dependency_relation_identity(dialect, selected_table, schema_scope);
            if normalize_dialect(dialect) == "mysql" {
                if let Some((selected_database, relation)) = selected_identity.split_once('.') {
                    if selected_database == database {
                        selected_identity = relation.to_string();
                    }
                }
            }
            if snapshots
                .iter()
                .any(|(identity, _)| identity == &selected_identity)
            {
                continue;
            }

            if uses_schema_scope(dialect) && !selected_table.contains('.') {
                let candidates = snapshots
                    .iter()
                    .filter(|(identity, _)| {
                        identity.rsplit('.').next() == Some(selected_table.as_str())
                            && schema_scope
                                .map(str::trim)
                                .filter(|schema| !schema.is_empty())
                                .map(|schema| identity.starts_with(&format!("{schema}.")))
                                .unwrap_or(true)
                    })
                    .collect::<Vec<_>>();
                match candidates.as_slice() {
                    [_] => continue,
                    [] => {
                        return Err(SchemaDiffApiError::Validation(format!(
                            "Selected target table `{selected_table}` is absent from the complete target dependency catalog"
                        )));
                    }
                    _ => {
                        return Err(SchemaDiffApiError::Validation(format!(
                            "Selected target table `{selected_table}` has an ambiguous schema identity in the complete target dependency catalog"
                        )));
                    }
                }
            }

            return Err(SchemaDiffApiError::Validation(format!(
                "Selected target table `{selected_table}` is absent from the complete target dependency catalog"
            )));
        }

        Ok::<_, SchemaDiffApiError>((snapshots, table_count))
    })
    .await
    .map_err(|_| {
        SchemaDiffApiError::Internal(
            "Reading the target foreign-key dependency catalog exceeded 30 seconds; scope the target selection or retry after reducing catalog load.".into(),
        )
    })??;

    tracing::info!(
        table_count,
        elapsed_ms = started_at.elapsed().as_millis(),
        "Schema Diff target dependency catalog read"
    );
    Ok(snapshots)
}

pub async fn read_target_table_identities(
    driver: &dyn DatabaseDriver,
    handle: &ConnectionHandle,
    database: &str,
    dialect: &str,
    schema_scope: Option<&str>,
) -> Result<Vec<super::super::object_identity::SchemaObjectIdentity>, SchemaDiffApiError> {
    let metadata_database = schema_catalog_database(dialect, Some(database));
    // 表清单读取走窄契约，而不是整块驱动。
    let catalog = LegacyCatalogReader::new(driver);
    let tables = catalog
        .get_tables(handle, metadata_database, None)
        .await
        .map_err(SchemaDiffApiError::Driver)?;
    Ok(table_identities_from_catalog(
        &tables,
        dialect,
        schema_scope,
        Some(metadata_database),
    ))
}
