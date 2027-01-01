//! SQL-file structure object planning and dialect rendering.

use std::collections::HashMap;

use datazen_driver_api::{DatabaseDriver, IRForeignKey, IRIndex, IRTableObjects, TableSchema};

use super::error::TransferError;
use super::model::{
    DdlPreviewItem, DdlPreviewKind, TableInspectResult, TableMappingStatus, TransferJob,
};
use super::sql_file::{create_table_sql, create_table_sql_with_target, target_table_ref};
use super::structure::table_mapping_for;
use crate::migration::data_transfer::transfer::adapter::{SyncSourceAdapter, SyncTargetAdapter};

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum NamedStructureObject {
    Index,
    ForeignKey,
}

type PlannedObjectNames = HashMap<(NamedStructureObject, String, String), (String, String)>;

fn ensure_unique_object_name(
    seen: &mut PlannedObjectNames,
    target_adapter: &dyn SyncTargetAdapter,
    kind: NamedStructureObject,
    name: &str,
    target_table: &str,
    source_table: &str,
) -> Result<(), TransferError> {
    let table_scoped = match kind {
        NamedStructureObject::Index => target_adapter.index_names_are_table_scoped(),
        NamedStructureObject::ForeignKey => target_adapter.foreign_key_names_are_table_scoped(),
    };
    let case_sensitive = target_adapter.object_names_are_case_sensitive();
    let namespace = if table_scoped {
        if case_sensitive {
            target_table.to_string()
        } else {
            target_table.to_ascii_lowercase()
        }
    } else {
        "<target-schema>".into()
    };
    let normalized_name = if case_sensitive {
        name.to_string()
    } else {
        name.to_ascii_lowercase()
    };
    let key = (kind, namespace, normalized_name);
    if let Some((previous_source, previous_target)) = seen.get(&key) {
        let object_kind = match kind {
            NamedStructureObject::Index => "index",
            NamedStructureObject::ForeignKey => "foreign key",
        };
        return Err(TransferError::validation(format!(
            "target {object_kind} name '{}' collides between '{}.{}' and '{}.{}'; rename one source object before transfer",
            name, previous_source, previous_target, source_table, target_table
        )));
    }
    seen.insert(key, (source_table.to_string(), target_table.to_string()));
    Ok(())
}

fn object_column_mapping<'a>(
    mapping: Option<&'a super::model::TableMapping>,
    source_column: &str,
) -> Result<String, TransferError> {
    let Some(mapping) = mapping else {
        return Ok(source_column.to_string());
    };
    if mapping.column_mappings.is_empty() {
        return Ok(source_column.to_string());
    }
    let Some(column) = mapping
        .column_mappings
        .iter()
        .find(|column| column.source_column == source_column)
    else {
        return Err(TransferError::validation(format!(
            "source constraint column '{}' is not mapped",
            source_column
        )));
    };
    if column.skip || column.target_column.trim().is_empty() {
        return Err(TransferError::validation(format!(
            "source constraint column '{}' is skipped or has no target name",
            source_column
        )));
    }
    Ok(column.target_column.clone())
}

fn map_index_columns(
    index: &IRIndex,
    mapping: Option<&super::model::TableMapping>,
) -> Result<IRIndex, TransferError> {
    Ok(IRIndex {
        name: index.name.clone(),
        columns: index
            .columns
            .iter()
            .map(|column| object_column_mapping(mapping, column))
            .collect::<Result<Vec<_>, _>>()?,
        is_unique: index.is_unique,
        is_primary: index.is_primary,
        index_type: index.index_type.clone(),
    })
}

fn map_foreign_key_columns(
    foreign_key: &IRForeignKey,
    source_mapping: Option<&super::model::TableMapping>,
    referenced_mapping: Option<&super::model::TableMapping>,
) -> Result<IRForeignKey, TransferError> {
    if foreign_key.columns.len() != foreign_key.referenced_columns.len() {
        return Err(TransferError::validation(format!(
            "foreign key '{}' has mismatched column lists",
            foreign_key.name
        )));
    }
    Ok(IRForeignKey {
        name: foreign_key.name.clone(),
        columns: foreign_key
            .columns
            .iter()
            .map(|column| object_column_mapping(source_mapping, column))
            .collect::<Result<Vec<_>, _>>()?,
        referenced_table: foreign_key.referenced_table.clone(),
        referenced_columns: foreign_key
            .referenced_columns
            .iter()
            .map(|column| object_column_mapping(referenced_mapping, column))
            .collect::<Result<Vec<_>, _>>()?,
        on_update: foreign_key.on_update.clone(),
        on_delete: foreign_key.on_delete.clone(),
    })
}

/// Parents before children, so a data write can satisfy the target's foreign
/// keys in the same order the structure plan creates the tables in.
pub(crate) fn structure_table_order(
    inspected: &[TableInspectResult],
    schemas: &HashMap<String, TableSchema>,
    job: &TransferJob,
) -> Result<Vec<String>, TransferError> {
    use std::collections::{BTreeSet, HashMap as StdHashMap};

    let selected: BTreeSet<String> = inspected
        .iter()
        .filter(|table| table.enabled && schemas.contains_key(&table.source_table))
        .map(|table| table.source_table.clone())
        .collect();
    let mut target_names = StdHashMap::new();
    for source in &selected {
        let mapping = table_mapping_for(job, source).ok_or_else(|| {
            TransferError::validation(format!("missing table mapping for '{source}'"))
        })?;
        target_names.insert(source.clone(), mapping.target_table.clone());
    }

    // Edges point from a referenced parent to its child. Foreign keys are
    // emitted after all data, but this ordering still makes the artifact
    // deterministic and gives consumers a safe table creation sequence.
    let mut outgoing: StdHashMap<String, BTreeSet<String>> = StdHashMap::new();
    let mut indegree: StdHashMap<String, usize> =
        selected.iter().map(|table| (table.clone(), 0)).collect();
    for source in &selected {
        let schema = schemas.get(source).ok_or_else(|| {
            TransferError::validation(format!("source schema is unavailable for '{source}'"))
        })?;
        for foreign_key in &schema.foreign_keys {
            let referenced_source =
                canonical_source_table_name(&foreign_key.referenced_table, job, &selected)?;
            if referenced_source == *source {
                continue;
            }
            let children = outgoing.entry(referenced_source).or_default();
            if children.insert(source.clone()) {
                *indegree.entry(source.clone()).or_default() += 1;
            }
        }
    }

    let mut ready: BTreeSet<(String, String)> = indegree
        .iter()
        .filter(|(_, degree)| **degree == 0)
        .map(|(source, _)| {
            (
                target_names.get(source).cloned().unwrap_or_default(),
                source.clone(),
            )
        })
        .collect();
    let mut order = Vec::with_capacity(selected.len());
    while let Some((_, source)) = ready.pop_first() {
        order.push(source.clone());
        if let Some(children) = outgoing.get(&source) {
            for child in children {
                let degree = indegree
                    .get_mut(child)
                    .ok_or_else(|| TransferError::validation("invalid FK dependency graph"))?;
                *degree -= 1;
                if *degree == 0 {
                    ready.insert((
                        target_names.get(child).cloned().unwrap_or_default(),
                        child.clone(),
                    ));
                }
            }
        }
    }
    if order.len() != selected.len() {
        // Cycles are valid when constraints are deferred until after data.
        // Keep the cyclic remainder stable rather than emitting source order.
        let emitted: BTreeSet<_> = order.iter().cloned().collect();
        order.extend(
            selected
                .iter()
                .filter(|source| !emitted.contains(*source))
                .cloned(),
        );
    }
    Ok(order)
}

fn structure_has_cycle(
    tables: &[TableInspectResult],
    schemas: &HashMap<String, TableSchema>,
    job: &TransferJob,
) -> Result<bool, TransferError> {
    use std::collections::{BTreeSet, HashMap as StdHashMap};

    let selected: BTreeSet<String> = tables
        .iter()
        .filter(|table| table.enabled && schemas.contains_key(&table.source_table))
        .map(|table| table.source_table.clone())
        .collect();
    let mut outgoing: StdHashMap<String, BTreeSet<String>> = StdHashMap::new();
    let mut indegree: StdHashMap<String, usize> =
        selected.iter().map(|table| (table.clone(), 0)).collect();
    for source in &selected {
        let schema = schemas.get(source).ok_or_else(|| {
            TransferError::validation(format!("source schema is unavailable for '{source}'"))
        })?;
        for foreign_key in &schema.foreign_keys {
            let parent =
                canonical_source_table_name(&foreign_key.referenced_table, job, &selected)?;
            if parent != *source && outgoing.entry(parent).or_default().insert(source.clone()) {
                *indegree.entry(source.clone()).or_default() += 1;
            }
        }
    }
    let mut ready: BTreeSet<String> = indegree
        .iter()
        .filter(|(_, degree)| **degree == 0)
        .map(|(table, _)| table.clone())
        .collect();
    let mut visited = 0;
    while let Some(source) = ready.pop_first() {
        visited += 1;
        if let Some(children) = outgoing.get(&source) {
            for child in children {
                let degree = indegree
                    .get_mut(child)
                    .ok_or_else(|| TransferError::validation("invalid FK dependency graph"))?;
                *degree -= 1;
                if *degree == 0 {
                    ready.insert(child.clone());
                }
            }
        }
    }
    Ok(visited != selected.len())
}

/// Split a driver-reported relation name into its identifier segments.
///
/// Each driver renders a relation in its own dialect: PostgreSQL and MySQL
/// write `schema.table`, while SQL Server writes `[schema].[table]` and may
/// carry a dot *inside* a bracketed identifier (`[my.schema].[orders]`).
/// Splitting on the first `.` therefore reads a bracketed name as four
/// segments and loses the reference; this scanner honours `[]`, `""` and
/// backtick quoting and unquotes each segment as it goes.
fn qualified_name_segments(name: &str) -> Vec<String> {
    let mut segments = Vec::new();
    let mut current = String::new();
    let mut chars = name.trim().chars().peekable();
    while let Some(character) = chars.next() {
        match character {
            '[' => {
                while let Some(inner) = chars.next() {
                    if inner == ']' {
                        if chars.peek() == Some(&']') {
                            chars.next();
                            current.push(']');
                            continue;
                        }
                        break;
                    }
                    current.push(inner);
                }
            }
            '"' => {
                while let Some(inner) = chars.next() {
                    if inner == '"' {
                        if chars.peek() == Some(&'"') {
                            chars.next();
                            current.push('"');
                            continue;
                        }
                        break;
                    }
                    current.push(inner);
                }
            }
            '`' => {
                while let Some(inner) = chars.next() {
                    if inner == '`' {
                        if chars.peek() == Some(&'`') {
                            chars.next();
                            current.push('`');
                            continue;
                        }
                        break;
                    }
                    current.push(inner);
                }
            }
            '.' => {
                segments.push(std::mem::take(&mut current));
            }
            other => current.push(other),
        }
    }
    segments.push(current);
    segments
}

/// Resolve driver-reported FK names to the source mapping key. PostgreSQL
/// reports `schema.table`, SQL Server reports `[schema].[table]`; the transfer
/// plan keys tables by their selected bare name, so strip only the explicitly
/// selected schema. An FK into any other schema remains a dependency error
/// instead of being guessed by its final name segment.
fn canonical_source_table_name(
    referenced_table: &str,
    job: &TransferJob,
    selected: &std::collections::BTreeSet<String>,
) -> Result<String, TransferError> {
    if selected.contains(referenced_table) {
        return Ok(referenced_table.to_string());
    }
    let segments = qualified_name_segments(referenced_table);
    if let Some(table) = segments.last() {
        let schema = match segments.len() {
            0 | 1 => None,
            _ => segments.get(segments.len() - 2),
        };
        let schema_matches = match schema {
            Some(schema) => job.source.normalized_schema() == Some(schema.as_str()),
            // An unqualified reference comes from the session's schema, which
            // is the schema this transfer reads from.
            None => true,
        };
        if schema_matches && selected.contains(table) {
            return Ok(table.clone());
        }
    }
    Err(TransferError::validation(format!(
        "foreign key references unselected or out-of-scope table '{referenced_table}'"
    )))
}

/// Build the reviewed database-target structure plan. Preview stores this
/// sequence on the server-side plan and execution consumes it verbatim, so
/// table/object ordering and all name mappings are fixed before the first
/// target write.
pub fn build_database_structure_plan(
    source_adapter: &dyn SyncSourceAdapter,
    target_adapter: &dyn SyncTargetAdapter,
    job: &TransferJob,
    inspected: &[TableInspectResult],
    source_schemas: &HashMap<String, TableSchema>,
) -> Result<Vec<DdlPreviewItem>, TransferError> {
    let create_tables: Vec<_> = inspected
        .iter()
        .filter(|table| {
            table.enabled
                && (table.status == TableMappingStatus::CreateNew
                    || (job.mode == super::model::TransferMode::StructureAndData
                        && job.write_mode == super::model::WriteMode::DropCreateInsert
                        && table.status == TableMappingStatus::Matched))
                && source_schemas.contains_key(&table.source_table)
        })
        .cloned()
        .collect();
    let is_drop_create = job.mode == super::model::TransferMode::StructureAndData
        && job.write_mode == super::model::WriteMode::DropCreateInsert;
    if is_drop_create && structure_has_cycle(&create_tables, source_schemas, job)? {
        return Err(TransferError::unsupported(
            "Drop + Create cannot safely replace mutually referencing tables; use Insert or remove the cycle before retrying",
        ));
    }
    let order = structure_table_order(&create_tables, source_schemas, job)?;
    let mut statements = Vec::new();
    let mut object_sets = Vec::new();

    if is_drop_create {
        for source_table in order.iter().rev() {
            let table = create_tables
                .iter()
                .find(|table| table.source_table == *source_table)
                .ok_or_else(|| TransferError::validation("structure table disappeared"))?;
            let ddl = format!(
                "DROP TABLE IF EXISTS {}",
                super::structure::target_relation_ref(job, &table.target_table, target_adapter)
            );
            statements.push(DdlPreviewItem {
                source_table: source_table.clone(),
                target_table: table.target_table.clone(),
                ddl,
                kind: DdlPreviewKind::DropTable,
                depends_on: Vec::new(),
            });
        }
    }

    for source_table in &order {
        let table = create_tables
            .iter()
            .find(|table| table.source_table == *source_table)
            .ok_or_else(|| TransferError::validation("structure table disappeared"))?;
        let schema = source_schemas.get(source_table).ok_or_else(|| {
            TransferError::validation(format!("source schema is unavailable for '{source_table}'"))
        })?;
        let ddl = super::structure::mapped_create_ddl(
            source_adapter,
            target_adapter,
            schema,
            table,
            job,
        )?;
        statements.push(DdlPreviewItem {
            source_table: source_table.clone(),
            target_table: table.target_table.clone(),
            ddl,
            kind: DdlPreviewKind::Table,
            depends_on: Vec::new(),
        });

        object_sets.push((
            source_table.clone(),
            table.target_table.clone(),
            source_adapter.table_objects_to_ir(schema),
        ));
    }

    let selected: std::collections::BTreeSet<String> = create_tables
        .iter()
        .map(|table| table.source_table.clone())
        .collect();
    let mut indexes = Vec::new();
    let mut foreign_keys = Vec::new();
    let mut seen_names = PlannedObjectNames::new();
    for (source_table, target_table, objects) in object_sets {
        let mapping = table_mapping_for(job, &source_table);
        for index in objects.indexes.iter().filter(|index| !index.is_primary) {
            let mapped = map_index_columns(index, mapping)?;
            let table = create_tables
                .iter()
                .find(|table| table.source_table == source_table)
                .ok_or_else(|| TransferError::validation("structure table disappeared"))?;
            let schema = source_schemas.get(&source_table).ok_or_else(|| {
                TransferError::validation(format!(
                    "source schema is unavailable for '{source_table}'"
                ))
            })?;
            let target_ir = super::structure::mapped_target_table_ir(
                source_adapter,
                target_adapter,
                schema,
                table,
                job,
            )?;
            let mut index_columns = Vec::with_capacity(mapped.columns.len());
            for column_name in &mapped.columns {
                let column = target_ir
                    .columns
                    .iter()
                    .find(|column| column.name == *column_name)
                    .ok_or_else(|| {
                        TransferError::validation(format!(
                            "mapped target index column '{column_name}' was not created"
                        ))
                    })?;
                index_columns.push(column.clone());
            }
            target_adapter
                .validate_index_columns(&index_columns)
                .map_err(|error| {
                    TransferError::unsupported(format!(
                        "cannot preserve index '{}' on '{}': {error}",
                        index.name, source_table
                    ))
                })?;
            let table_ref =
                super::structure::target_relation_ref(job, &target_table, target_adapter);
            let ddl = target_adapter
                .render_index_ddl(&table_ref, &mapped)
                .map_err(|error| {
                    TransferError::unsupported(format!(
                        "cannot preserve index '{}' on '{}': {error}",
                        index.name, source_table
                    ))
                })?;
            if let Some(ddl) = ddl {
                ensure_unique_object_name(
                    &mut seen_names,
                    target_adapter,
                    NamedStructureObject::Index,
                    &mapped.name,
                    &target_table,
                    &source_table,
                )?;
                indexes.push(DdlPreviewItem {
                    source_table: source_table.clone(),
                    target_table: target_table.clone(),
                    ddl,
                    kind: DdlPreviewKind::Index,
                    depends_on: vec![source_table.clone()],
                });
            }
        }
        for foreign_key in objects.foreign_keys {
            let referenced_source =
                canonical_source_table_name(&foreign_key.referenced_table, job, &selected)?;
            let referenced_mapping =
                table_mapping_for(job, &referenced_source).ok_or_else(|| {
                    TransferError::validation(format!(
                        "foreign key '{}' references unmapped table '{}'",
                        foreign_key.name, foreign_key.referenced_table
                    ))
                })?;
            let mapped = map_foreign_key_columns(&foreign_key, mapping, Some(referenced_mapping))?;
            let child_ref =
                super::structure::target_relation_ref(job, &target_table, target_adapter);
            let parent_ref = super::structure::target_relation_ref(
                job,
                &referenced_mapping.target_table,
                target_adapter,
            );
            let ddl = target_adapter
                .render_foreign_key_ddl(&child_ref, &mapped, &parent_ref)
                .map_err(|error| {
                    TransferError::unsupported(format!(
                        "cannot preserve foreign key '{}' on '{}': {error}",
                        foreign_key.name, source_table
                    ))
                })?;
            ensure_unique_object_name(
                &mut seen_names,
                target_adapter,
                NamedStructureObject::ForeignKey,
                &mapped.name,
                &target_table,
                &source_table,
            )?;
            foreign_keys.push(DdlPreviewItem {
                source_table: source_table.clone(),
                target_table: target_table.clone(),
                ddl,
                kind: DdlPreviewKind::ForeignKey,
                depends_on: vec![referenced_source],
            });
        }
    }
    indexes.sort_by(|left, right| {
        left.target_table
            .cmp(&right.target_table)
            .then(left.ddl.cmp(&right.ddl))
    });
    foreign_keys.sort_by(|left, right| {
        left.target_table
            .cmp(&right.target_table)
            .then(left.ddl.cmp(&right.ddl))
    });
    statements.extend(indexes);
    statements.extend(foreign_keys);
    Ok(statements)
}

/// Render every SQL-file structure object in a deterministic, dependency-aware
/// sequence. The returned vector is copied into the immutable transfer plan by
/// the command layer and consumed verbatim at execution time.
pub fn build_structure_plan(
    source_adapter: Option<&dyn SyncSourceAdapter>,
    target_adapter: Option<&dyn SyncTargetAdapter>,
    target_driver: &dyn DatabaseDriver,
    job: &TransferJob,
    inspected: &[TableInspectResult],
    source_schemas: &HashMap<String, TableSchema>,
) -> Result<Vec<DdlPreviewItem>, TransferError> {
    super::sql_file::validate_target_dialect_job(job)?;
    if let Some(target) = job.sql_file_target.as_ref() {
        super::sql_file::validate_target_scope_for_driver(target_driver, target)?;
    }
    let order = structure_table_order(inspected, source_schemas, job)?;
    let mut statements = Vec::new();
    let mut object_sets: Vec<(String, String, IRTableObjects)> = Vec::new();

    for source_table in &order {
        let table = inspected
            .iter()
            .find(|table| table.enabled && table.source_table == *source_table)
            .ok_or_else(|| TransferError::validation("structure table disappeared"))?;
        let schema = source_schemas.get(source_table).ok_or_else(|| {
            TransferError::validation(format!("source schema is unavailable for '{source_table}'"))
        })?;
        let mapping = table_mapping_for(job, source_table);
        let ddl_override = mapping
            .and_then(|mapping| mapping.ddl_override.as_deref())
            .map(str::trim)
            .filter(|ddl| !ddl.is_empty());
        let ddl = match ddl_override {
            Some(ddl) => ddl.to_string(),
            None => match (source_adapter, target_adapter) {
                (Some(source_adapter), Some(target_adapter)) => create_table_sql_with_target(
                    source_adapter,
                    target_adapter,
                    target_driver,
                    job,
                    table,
                    schema,
                )?,
                _ => create_table_sql(target_driver, job, table, schema)?,
            },
        };
        statements.push(DdlPreviewItem {
            source_table: source_table.clone(),
            target_table: table.target_table.clone(),
            ddl,
            kind: DdlPreviewKind::Table,
            depends_on: Vec::new(),
        });

        let (Some(source_adapter), Some(_)) = (source_adapter, target_adapter) else {
            if !schema.indexes.is_empty() || !schema.foreign_keys.is_empty() {
                return Err(TransferError::unsupported(format!(
                    "SQL-file structure objects on '{}' require a registered source IR adapter",
                    source_table
                )));
            }
            continue;
        };
        object_sets.push((
            source_table.clone(),
            table.target_table.clone(),
            source_adapter.table_objects_to_ir(schema),
        ));
    }

    let mut indexes = Vec::new();
    let mut foreign_keys = Vec::new();
    let Some(target_adapter) = target_adapter else {
        if object_sets.is_empty() {
            return Ok(statements);
        }
        return Err(TransferError::unsupported(
            "SQL-file structure objects require a target IR adapter",
        ));
    };
    let mut seen_names = PlannedObjectNames::new();
    for (source_table, target_table, objects) in object_sets {
        let mapping = table_mapping_for(job, &source_table);
        for index in objects.indexes.iter().filter(|index| !index.is_primary) {
            let mapped = map_index_columns(index, mapping)?;
            let table_ref = target_table_ref(target_driver, job, &target_table);
            let rendered = target_adapter
                .render_index_ddl(&table_ref, &mapped)
                .map_err(|error| {
                    TransferError::unsupported(format!(
                        "cannot render index '{}' on '{}': {error}",
                        index.name, source_table
                    ))
                })?;
            if let Some(ddl) = rendered {
                ensure_unique_object_name(
                    &mut seen_names,
                    target_adapter,
                    NamedStructureObject::Index,
                    &mapped.name,
                    &target_table,
                    &source_table,
                )?;
                indexes.push(DdlPreviewItem {
                    source_table: source_table.clone(),
                    target_table: target_table.clone(),
                    ddl,
                    kind: DdlPreviewKind::Index,
                    depends_on: vec![source_table.clone()],
                });
            }
        }
        for foreign_key in objects.foreign_keys {
            let selected: std::collections::BTreeSet<String> = order.iter().cloned().collect();
            let referenced_source =
                canonical_source_table_name(&foreign_key.referenced_table, job, &selected)?;
            let referenced_target =
                table_mapping_for(job, &referenced_source).ok_or_else(|| {
                    TransferError::validation(format!(
                        "foreign key '{}' references unmapped table '{}'",
                        foreign_key.name, foreign_key.referenced_table
                    ))
                })?;
            let mapped = map_foreign_key_columns(&foreign_key, mapping, Some(referenced_target))?;
            let child_ref = target_table_ref(target_driver, job, &target_table);
            let parent_ref = target_table_ref(target_driver, job, &referenced_target.target_table);
            let ddl = target_adapter
                .render_foreign_key_ddl(&child_ref, &mapped, &parent_ref)
                .map_err(|error| {
                    TransferError::unsupported(format!(
                        "cannot render foreign key '{}' on '{}': {error}",
                        foreign_key.name, source_table
                    ))
                })?;
            ensure_unique_object_name(
                &mut seen_names,
                target_adapter,
                NamedStructureObject::ForeignKey,
                &mapped.name,
                &target_table,
                &source_table,
            )?;
            foreign_keys.push(DdlPreviewItem {
                source_table: source_table.clone(),
                target_table: target_table.clone(),
                ddl,
                kind: DdlPreviewKind::ForeignKey,
                depends_on: vec![referenced_source],
            });
        }
    }
    indexes.sort_by(|left, right| {
        left.target_table
            .cmp(&right.target_table)
            .then(left.ddl.cmp(&right.ddl))
    });
    foreign_keys.sort_by(|left, right| {
        left.target_table
            .cmp(&right.target_table)
            .then(left.ddl.cmp(&right.ddl))
    });
    statements.extend(indexes);
    statements.extend(foreign_keys);
    Ok(statements)
}

#[cfg(test)]
mod database_plan_tests;

#[cfg(test)]
mod foreign_key_reference_tests;
