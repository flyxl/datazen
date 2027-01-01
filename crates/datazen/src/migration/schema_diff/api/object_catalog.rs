//! Object selection, catalog/definition snapshots and scoped dependency evidence.
use super::super::{
    object_identity::SchemaObjectDependencySnapshot, object_selection::object_identity,
    objects::SchemaObjectSnapshot, types::uses_schema_scope, unified_scope::MySqlViewScopeContext,
};
use super::{schema_catalog_database, SchemaDiffApiError};
use datazen_driver_api::{
    CatalogReader, ConnectionHandle, DatabaseDriver, DatabaseObject, LegacyCatalogReader,
    ObjectKind,
};
use std::collections::{BTreeSet, HashSet};

fn object_selector(object: &DatabaseObject) -> String {
    object
        .schema
        .as_deref()
        .map(|schema| format!("{schema}.{}", object.name))
        .unwrap_or_else(|| object.name.clone())
}

fn object_selector_with_metadata(object: &DatabaseObject) -> String {
    let base = object_selector(object);
    match ObjectKind::parse(&object.kind) {
        Some(ObjectKind::Function) | Some(ObjectKind::Procedure) => object
            .signature
            .as_deref()
            .map(|signature| format!("{base}({signature})"))
            .unwrap_or(base),
        Some(ObjectKind::Trigger) => object
            .target_name
            .as_deref()
            .map(|target| {
                let target = object
                    .target_schema
                    .as_deref()
                    .map(|schema| format!("{schema}.{target}"))
                    .unwrap_or_else(|| target.to_owned());
                format!("{base} ON {target}")
            })
            .unwrap_or(base),
        _ => base,
    }
}

pub fn select_schema_object_pair(
    source: &[DatabaseObject],
    target: &[DatabaseObject],
    requested: &[String],
) -> Result<(Vec<DatabaseObject>, Vec<DatabaseObject>), SchemaDiffApiError> {
    let mut source_selected = Vec::new();
    let mut target_selected = Vec::new();
    for raw in requested {
        let name = raw.trim();
        let source_matches = source
            .iter()
            .filter(|object| {
                object.name == name
                    || object_selector(object) == name
                    || object_selector_with_metadata(object) == name
            })
            .collect::<Vec<_>>();
        let target_matches = target
            .iter()
            .filter(|object| {
                object.name == name
                    || object_selector(object) == name
                    || object_selector_with_metadata(object) == name
            })
            .collect::<Vec<_>>();
        if source_matches.len() > 1
            || target_matches.len() > 1
            || (source_matches.is_empty() && target_matches.is_empty())
        {
            return Err(SchemaDiffApiError::Validation(format!(
                "Schema object selector `{name}` must identify exactly one available object"
            )));
        }
        if let Some(object) = source_matches.first() {
            source_selected.push((*object).clone());
        }
        if let Some(object) = target_matches.first() {
            target_selected.push((*object).clone());
        }
    }
    Ok((source_selected, target_selected))
}

pub async fn list_schema_objects(
    driver: &dyn DatabaseDriver,
    handle: &ConnectionHandle,
    kind: ObjectKind,
) -> Result<Vec<DatabaseObject>, SchemaDiffApiError> {
    let result = datazen_driver_api::execute_schema_object_command(
        driver,
        &driver.driver_type(),
        handle,
        "list_objects",
        serde_json::json!({ "kind": kind.as_str() }),
    )
    .await
    .map_err(SchemaDiffApiError::Driver)?;
    result
        .data
        .get("objects")
        .cloned()
        .map(serde_json::from_value)
        .transpose()
        .map_err(|error| {
            SchemaDiffApiError::Internal(format!("invalid {} metadata: {error}", kind.as_str()))
        })
        .map(|objects| objects.unwrap_or_default())
}

pub async fn fetch_schema_object(
    driver: &dyn DatabaseDriver,
    handle: &ConnectionHandle,
    object: &DatabaseObject,
) -> Result<SchemaObjectSnapshot, SchemaDiffApiError> {
    let kind = ObjectKind::parse(&object.kind).ok_or_else(|| {
        SchemaDiffApiError::Validation(format!("Unsupported schema object kind `{}`", object.kind))
    })?;
    let result = datazen_driver_api::execute_schema_object_command(
        driver,
        &driver.driver_type(),
        handle,
        "get_object_ddl",
        serde_json::json!({
            "kind": kind.as_str(),
            "name": object.name,
            "schema": object.schema,
            "signature": object.signature,
            "targetSchema": object.target_schema,
            "targetName": object.target_name,
        }),
    )
    .await
    .map_err(SchemaDiffApiError::Driver)?;
    let definition = result
        .data
        .get("ddl")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .trim()
        .to_owned();
    let mysql_view_metadata = result
        .data
        .get("viewMetadata")
        .cloned()
        .map(serde_json::from_value::<datazen_driver_api::MySqlViewMetadata>)
        .transpose()
        .map_err(|error| {
            SchemaDiffApiError::Internal(format!("invalid MySQL view creation metadata: {error}"))
        })?;
    if definition.is_empty() {
        return Err(SchemaDiffApiError::Validation(format!(
            "{} {} disappeared while it was being inspected",
            kind.as_str(),
            object.name
        )));
    }
    Ok(match kind {
        ObjectKind::View => {
            let mut snapshot =
                SchemaObjectSnapshot::view(object.schema.as_deref(), &object.name, &definition);
            snapshot.mysql_view_metadata = mysql_view_metadata;
            snapshot
        }
        ObjectKind::Function | ObjectKind::Procedure => SchemaObjectSnapshot::routine(
            kind,
            object.schema.as_deref(),
            &object.name,
            object.signature.as_deref(),
            &definition,
        ),
        ObjectKind::Trigger => SchemaObjectSnapshot::trigger(
            object.schema.as_deref(),
            &object.name,
            object.target_schema.as_deref(),
            object.target_name.as_deref().ok_or_else(|| {
                SchemaDiffApiError::Validation(format!(
                    "Trigger {} has no target relation",
                    object.name
                ))
            })?,
            &definition,
        ),
        ObjectKind::Sequence => {
            SchemaObjectSnapshot::sequence(object.schema.as_deref(), &object.name, &definition)
        }
        ObjectKind::Type => SchemaObjectSnapshot::type_definition(
            object.schema.as_deref(),
            &object.name,
            &definition,
        ),
        _ => {
            return Err(SchemaDiffApiError::Validation(format!(
                "{} migration is not supported",
                kind.as_str()
            )))
        }
    })
}

pub async fn read_target_object_catalog(
    driver: &dyn DatabaseDriver,
    handle: &ConnectionHandle,
    database: &str,
    dialect: &str,
    schema_scope: Option<&str>,
    complete: &mut bool,
) -> (Vec<DatabaseObject>, Vec<SchemaObjectDependencySnapshot>) {
    let metadata_database = schema_catalog_database(dialect, Some(database));
    // 表清单读取走窄契约；对象依赖查询仍是驱动命令通道。
    let catalog = LegacyCatalogReader::new(driver);
    let mut objects = Vec::new();
    for kind in UNIFIED_OBJECT_KINDS {
        match list_schema_objects(driver, handle, kind).await {
            Ok(list) => objects.extend(list),
            Err(error) => {
                *complete = false;
                tracing::warn!(kind = kind.as_str(), %error, "Unified target object catalog is incomplete");
            }
        }
    }
    let mut dependency_objects = objects.clone();
    match catalog.get_tables(handle, metadata_database, None).await {
        Ok(tables) => {
            dependency_objects.extend(
                tables
                    .into_iter()
                    .filter(|table| {
                        matches!(table.table_type, datazen_driver_api::TableType::Table)
                    })
                    .map(|table| DatabaseObject {
                        kind: ObjectKind::Table.as_str().into(),
                        schema: table.schema.or_else(|| {
                            if uses_schema_scope(dialect) {
                                schema_scope.map(str::to_owned)
                            } else {
                                Some(metadata_database.to_owned())
                            }
                        }),
                        name: table.name,
                        signature: None,
                        target_schema: None,
                        target_name: None,
                    }),
            );
        }
        Err(error) => {
            *complete = false;
            tracing::warn!(%error, "Unified target table catalog is incomplete");
        }
    }
    let mut identities = HashSet::new();
    let mut snapshots = Vec::with_capacity(dependency_objects.len());
    for object in &dependency_objects {
        if ObjectKind::parse(&object.kind).is_none() {
            *complete = false;
            continue;
        }
        let identity = object_identity(object);
        if !identities.insert(identity.clone()) {
            *complete = false;
            continue;
        }
        let snapshot = fetch_object_dependency_snapshot(driver, handle, object).await;
        snapshots.push(snapshot.unwrap_or_else(|| SchemaObjectDependencySnapshot {
            identity,
            dependencies: None,
            type_dependency_usages: None,
            sequence_dependency_usages: None,
        }));
    }
    (objects, snapshots)
}

pub async fn fetch_object_snapshot(
    driver: &dyn DatabaseDriver,
    handle: &ConnectionHandle,
    object: &DatabaseObject,
) -> Result<SchemaObjectSnapshot, SchemaDiffApiError> {
    let mut snapshot = fetch_schema_object(driver, handle, object).await?;
    if let Some(dependencies) = fetch_object_dependency_snapshot(driver, handle, object).await {
        snapshot.dependencies = dependencies.dependencies;
        snapshot.sequence_dependency_usages = dependencies.sequence_dependency_usages;
    }
    Ok(snapshot)
}

pub async fn fetch_object_dependency_snapshot(
    driver: &dyn DatabaseDriver,
    handle: &ConnectionHandle,
    object: &DatabaseObject,
) -> Option<SchemaObjectDependencySnapshot> {
    let result = datazen_driver_api::execute_schema_object_command(
        driver,
        &driver.driver_type(),
        handle,
        "get_object_dependencies",
        serde_json::json!({
            "kind": object.kind,
            "name": object.name,
            "schema": object.schema,
            "signature": object.signature,
            "targetSchema": object.target_schema,
            "targetName": object.target_name,
        }),
    )
    .await
    .ok()?;
    if result
        .data
        .get("complete")
        .and_then(serde_json::Value::as_bool)
        != Some(true)
    {
        return None;
    }
    let dependencies =
        serde_json::from_value::<Vec<DatabaseObject>>(result.data.get("dependencies")?.clone())
            .ok()?;
    let mut identities = dependencies
        .iter()
        .map(strict_object_identity)
        .collect::<Option<Vec<_>>>()?;
    identities.sort();
    identities.dedup();
    let type_dependency_usages = match result.data.get("typeDependencyUsages") {
        Some(value) => {
            let usages =
                serde_json::from_value::<Vec<TypeDependencyUsageWire>>(value.clone()).ok()?;
            let mut parsed = Vec::with_capacity(usages.len());
            for usage in usages {
                let kind = match usage.usage.as_str() {
                    "column_type" => super::super::object_identity::TypeDependencyUsageKind::ColumnType,
                    "expression" => super::super::object_identity::TypeDependencyUsageKind::Expression,
                    "constraint" => super::super::object_identity::TypeDependencyUsageKind::Constraint,
                    _ => return None,
                };
                let column_name = match kind {
                    super::super::object_identity::TypeDependencyUsageKind::ColumnType => {
                        let column = usage.column_name.filter(|name| !name.trim().is_empty())?;
                        Some(column)
                    }
                    super::super::object_identity::TypeDependencyUsageKind::Expression
                    | super::super::object_identity::TypeDependencyUsageKind::Constraint => {
                        if usage.column_name.is_some() {
                            return None;
                        }
                        None
                    }
                };
                parsed.push(super::super::object_identity::TypeDependencyUsage {
                    dependency: strict_object_identity(&usage.dependency)?,
                    usage: kind,
                    column_name,
                });
            }
            parsed.sort();
            parsed.dedup();
            if parsed.iter().any(|usage| {
                usage.dependency.kind != ObjectKind::Type || !identities.contains(&usage.dependency)
            }) {
                return None;
            }
            Some(parsed)
        }
        None => None,
    };
    let sequence_dependency_usages = match result.data.get("sequenceDependencyUsages") {
        Some(value) => {
            let usages =
                serde_json::from_value::<Vec<SequenceDependencyUsageWire>>(value.clone()).ok()?;
            let mut parsed = Vec::with_capacity(usages.len());
            for usage in usages {
                let sequence = strict_object_identity(&usage.sequence)?;
                let owner_table = strict_object_identity(&usage.owner_table)?;
                let column_name = usage.column_name.filter(|name| !name.trim().is_empty())?;
                if sequence.kind != ObjectKind::Sequence || owner_table.kind != ObjectKind::Table {
                    return None;
                }
                let usage_kind = match usage.usage.as_str() {
                    "column_default" => {
                        if object_identity(object).kind != ObjectKind::Table
                            || owner_table != object_identity(object)
                            || !identities.contains(&sequence)
                        {
                            return None;
                        }
                        super::super::object_identity::SequenceDependencyUsageKind::ColumnDefault
                    }
                    "owned_by" => {
                        if object_identity(object).kind != ObjectKind::Sequence
                            || sequence != object_identity(object)
                            || !identities.contains(&owner_table)
                        {
                            return None;
                        }
                        super::super::object_identity::SequenceDependencyUsageKind::OwnedBy
                    }
                    _ => return None,
                };
                parsed.push(super::super::object_identity::SequenceDependencyUsage {
                    sequence,
                    owner_table,
                    column_name,
                    usage: usage_kind,
                });
            }
            parsed.sort();
            parsed.dedup();
            Some(parsed)
        }
        None => None,
    };
    Some(SchemaObjectDependencySnapshot {
        identity: object_identity(object),
        dependencies: Some(identities),
        type_dependency_usages,
        sequence_dependency_usages,
    })
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct TypeDependencyUsageWire {
    dependency: DatabaseObject,
    usage: String,
    column_name: Option<String>,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct SequenceDependencyUsageWire {
    sequence: DatabaseObject,
    owner_table: DatabaseObject,
    column_name: Option<String>,
    usage: String,
}

fn strict_object_identity(
    object: &DatabaseObject,
) -> Option<super::super::object_identity::SchemaObjectIdentity> {
    Some(super::super::object_identity::SchemaObjectIdentity {
        kind: ObjectKind::parse(&object.kind)?,
        schema: object.schema.clone(),
        name: object.name.clone(),
        signature: object.signature.clone(),
        target_schema: object.target_schema.clone(),
        target_name: object.target_name.clone(),
    })
}

pub(super) async fn read_selected_object_catalog(
    driver: &dyn DatabaseDriver,
    handle: &ConnectionHandle,
    selectors: &[DatabaseObject],
) -> Result<Vec<DatabaseObject>, SchemaDiffApiError> {
    let mut catalog = Vec::new();
    let kinds = selectors
        .iter()
        .filter_map(|selector| ObjectKind::parse(&selector.kind))
        .collect::<BTreeSet<_>>();
    for kind in kinds {
        catalog.extend(list_schema_objects(driver, handle, kind).await?);
    }
    Ok(catalog)
}

pub async fn read_mysql_view_scope_context(
    driver: &dyn DatabaseDriver,
    handle: &ConnectionHandle,
) -> Option<MySqlViewScopeContext> {
    let result = driver
        .query(
            handle,
            "SELECT CURRENT_USER() AS `current_user`, @@character_set_client AS `character_set_client`, @@collation_connection AS `collation_connection`",
        )
        .await
        .ok()?;
    let read = |name: &str| {
        let index = result
            .columns
            .iter()
            .position(|column| column.name.eq_ignore_ascii_case(name))?;
        match result.rows.first()?.get(index)?.as_ref()? {
            datazen_driver_api::Value::String(value) => Some(value.clone()),
            datazen_driver_api::Value::Bytes(value) => {
                std::str::from_utf8(value).ok().map(str::to_owned)
            }
            _ => None,
        }
    };
    Some(MySqlViewScopeContext {
        current_user: read("current_user")?,
        character_set_client: read("character_set_client")?,
        collation_connection: read("collation_connection")?,
    })
}

const UNIFIED_OBJECT_KINDS: [ObjectKind; 6] = [
    ObjectKind::View,
    ObjectKind::Function,
    ObjectKind::Procedure,
    ObjectKind::Trigger,
    ObjectKind::Sequence,
    ObjectKind::Type,
];
