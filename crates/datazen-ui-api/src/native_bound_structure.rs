//! Identity carried through every phase of a scoped SQLite structure read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeStructureTarget {
    pub connection: String,
    pub session: u32,
    pub database: String,
    pub schema: String,
    pub table: String,
}
