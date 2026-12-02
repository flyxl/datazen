//! Resolve the current Rune shell's bare table keys without guessing a schema.
//!
//! The UI still sends table names rather than structured relation identities.
//! Preserve the namespace supplied by the live driver's catalog, and refuse
//! an ambiguous name rather than reading/writing whichever table is first.
use std::collections::{hash_map::Entry, HashMap};
use datazen_ui_api::native_batch_export::Relation;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct TableTarget {
    pub database: String,
    pub schema: Option<String>,
}

#[derive(Default)]
pub(super) struct LiveTableTargets {
    by_name: HashMap<String, Option<TableTarget>>,
    export: HashMap<String, HashMap<Relation, ExportRelation>>,
}

#[derive(Clone)]
pub(super) struct ExportRelation {
    pub physical_schema: Option<String>,
    pub is_view: bool,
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
        &mut self, database: &str, schema: &str, table: &datazen_driver_api::TableInfo,
    ) {
        let relation = Relation { schema: schema.to_owned(), name: table.name.clone() };
        self.export.entry(database.to_owned()).or_default().insert(relation, ExportRelation {
            physical_schema: table.schema.clone(),
            is_view: matches!(table.table_type, datazen_driver_api::TableType::View | datazen_driver_api::TableType::MaterializedView),
        });
    }

    pub fn export_relation(&self, database: &str, relation: &Relation) -> Option<&ExportRelation> {
        self.export.get(database)?.get(relation)
    }

    pub(super) fn sqlite_er_tables(&self, database: &str, schema: &str)
        -> Option<std::collections::BTreeSet<&str>>
    {
        let relations = self.export.get(database)?;
        Some(relations.iter().filter(|(identity, relation)|
            identity.schema == schema && !relation.is_view && relation.physical_schema.is_none()
        ).map(|(identity, _)| identity.name.as_str()).collect())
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
