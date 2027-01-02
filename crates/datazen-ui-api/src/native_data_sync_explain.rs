
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    pub inserts: u64,
    pub updates: u64,
    pub deletes: u64,
    pub unchanged_tables: u64,
    pub language: crate::BuiltinLanguage,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    NotConfigured,
    Failed,
}
