//! Identity carried through each phase of a scoped table or structure read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeStructureTarget {
    pub connection: String,
    pub session: u32,
    pub database: String,
    pub schema: String,
    pub table: String,
}

/// The exact catalog kind of a relation that the Navigator may delete.
/// Materialized views share the view menu label, but need their own SQL form.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeRelationKind {
    Table,
    View,
    MaterializedView,
}

/// Reserved schema names that destructive navigator actions must always reject.
/// The confirmation UI and live adapter both enforce this minimum protection.
pub fn protected_schema(schema: &str) -> bool {
    schema.starts_with("pg_") || schema == "information_schema"
}

impl NativeStructureTarget {
    pub fn is_present_in(&self, catalog: &crate::Catalog) -> bool {
        self.view_kind(catalog).is_some()
    }

    pub fn is_view_in(&self, catalog: &crate::Catalog) -> bool {
        self.view_kind(catalog) == Some(true)
    }

    fn view_kind(&self, catalog: &crate::Catalog) -> Option<bool> {
        let mut matches = catalog
            .databases
            .iter()
            .filter(|node| node.name == self.database)
            .flat_map(|node| &node.schemas)
            .filter(|node| node.name == self.schema)
            .flat_map(|node| {
                node.tables
                    .iter()
                    .map(|name| (name, false))
                    .chain(node.views.iter().map(|name| (name, true)))
            })
            .filter(|(name, _)| **name == self.table);
        let (_, is_view) = matches.next()?;
        matches.next().is_none().then_some(is_view)
    }
}
