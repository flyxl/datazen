//! Identity carried through each phase of a scoped table or structure read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeStructureTarget {
    pub connection: String,
    pub session: u32,
    pub database: String,
    pub schema: String,
    pub table: String,
}

impl NativeStructureTarget {
    pub fn is_present_in(&self, catalog: &crate::Catalog) -> bool {
        let mut matches = catalog
            .databases
            .iter()
            .filter(|node| node.name == self.database)
            .flat_map(|node| &node.schemas)
            .filter(|node| node.name == self.schema)
            .flat_map(|node| node.tables.iter().chain(&node.views))
            .filter(|name| **name == self.table);
        matches.next().is_some() && matches.next().is_none()
    }
}
