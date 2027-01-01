//! Resolve the current Rune shell's bare table keys without guessing a schema.
//!
//! The UI still sends table names rather than structured relation identities.
//! Preserve the namespace supplied by the live driver's catalog, and refuse
//! an ambiguous name rather than reading/writing whichever table is first.
use datazen_ui_api::native_batch_export::Relation;
use datazen_ui_api::native_saved_object_filter::SystemTables;
use std::collections::{hash_map::Entry, HashMap};
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct TableTarget {
    pub database: String,
    pub schema: Option<String>,
}

#[derive(Default)]
pub(super) struct LiveTableTargets {
    by_name: HashMap<String, Option<TableTarget>>,
    export: HashMap<String, HashMap<Relation, ExportRelation>>,
    pub(super) system_tables: Arc<SystemTables>,
}

#[derive(Clone)]
pub(super) struct ExportRelation {
    pub physical_schema: Option<String>,
    pub is_view: bool,
    pub is_materialized_view: bool,
    pub is_system_table: bool,
}

impl LiveTableTargets {
    pub fn remember(&mut self, database: &str, table: &datazen_driver_api::TableInfo) {
        if table.name.is_empty() {
            return;
        }
        let target = TableTarget {
            database: database.to_owned(),
            schema: table.schema.clone(),
        };
        match self.by_name.entry(table.name.clone()) {
            Entry::Vacant(entry) => {
                entry.insert(Some(target));
            }
            Entry::Occupied(mut entry) => {
                if entry.get().as_ref() != Some(&target) {
                    entry.insert(None);
                }
            }
        }
    }

    pub fn remember_export_relation(
        &mut self,
        database: &str,
        schema: &str,
        table: &datazen_driver_api::TableInfo,
    ) {
        if matches!(table.table_type, datazen_driver_api::TableType::SystemTable) {
            Arc::make_mut(&mut self.system_tables)
                .entry(database.to_owned())
                .or_default()
                .entry(schema.to_owned())
                .or_default()
                .insert(table.name.clone());
        }
        let relation = Relation {
            schema: schema.to_owned(),
            name: table.name.clone(),
        };
        self.export.entry(database.to_owned()).or_default().insert(
            relation,
            ExportRelation {
                physical_schema: table.schema.clone(),
                is_view: matches!(
                    &table.table_type,
                    datazen_driver_api::TableType::View
                        | datazen_driver_api::TableType::MaterializedView
                ),
                is_materialized_view: matches!(
                    &table.table_type,
                    datazen_driver_api::TableType::MaterializedView
                ),
                is_system_table: matches!(
                    &table.table_type,
                    datazen_driver_api::TableType::SystemTable
                ),
            },
        );
    }

    pub fn export_relation(&self, database: &str, relation: &Relation) -> Option<&ExportRelation> {
        self.export.get(database)?.get(relation)
    }

    /// Exactly one physical namespace must back the full displayed manifest.
    pub(super) fn er_schema(
        &self,
        database: &str,
        display_schema: &str,
        names: &[String],
    ) -> Option<Option<String>> {
        let relations = self.export.get(database)?;
        let mut scope = None;
        let mut manifest = std::collections::BTreeSet::new();
        for (identity, relation) in relations {
            if identity.schema != display_schema || relation.is_view {
                continue;
            }
            let physical_schema = scope.get_or_insert_with(|| relation.physical_schema.clone());
            if *physical_schema != relation.physical_schema {
                return None;
            }
            manifest.insert(identity.name.as_str());
        }
        let expected: std::collections::BTreeSet<_> = names.iter().map(String::as_str).collect();
        (names.len() == expected.len() && expected == manifest)
            .then_some(scope)
            .flatten()
    }

    /// Map one already resolved physical target to the unique catalog relation
    /// used by the ordinary view. Never synthesize a display schema for None.
    pub(super) fn ordinary_structure_schema(
        &self,
        table: &str,
        target: &TableTarget,
    ) -> Option<String> {
        let mut matches = self
            .export
            .iter()
            .flat_map(|(db, relations)| {
                relations
                    .iter()
                    .map(move |(relation, facts)| (db, relation, facts))
            })
            .filter(|(_, relation, _)| relation.name == table);
        let (database, relation, facts) = matches.next()?;
        (matches.next().is_none()
            && !facts.is_view
            && *database == target.database
            && facts.physical_schema == target.schema)
            .then(|| relation.schema.clone())
    }

    pub fn resolve(&self, table: &str) -> Result<TableTarget, String> {
        match self.by_name.get(table) {
            Some(Some(target)) => Ok(target.clone()),
            Some(None) => Err("This table name is ambiguous across namespaces.".into()),
            None => Err(
                "The live catalog does not contain this table. Refresh the catalog and retry."
                    .into(),
            ),
        }
    }
}

#[cfg(test)]
#[path = "live_table_targets/er_scope_tests.rs"]
mod er_scope_tests;
