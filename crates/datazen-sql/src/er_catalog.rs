/// An exact physical catalog identifier, never a dotted display path.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct ErRelationIdentity {
    pub database: String,
    pub schema: Option<String>,
    pub table: String,
}

/// Only unconditional, simple-column indexes can establish table-wide identity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ErPredictionIndex {
    pub name: String,
    pub unique: bool,
    pub columns: Vec<String>,
}

/// Incomplete/unsupported must never be interpreted as known-empty facts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ErPredictionMetadata {
    Unsupported,
    Incomplete,
    Complete { indexes: Vec<ErPredictionIndex> },
}

/// A diagram-only catalog projection, never a migration/Structure snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErTableMetadata {
    pub prediction: ErPredictionMetadata,
    pub relation: ErRelationIdentity,
    pub columns: Vec<ErColumnMetadata>,
    pub primary_keys: Vec<String>,
    pub foreign_keys: Vec<ErForeignKeyMetadata>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErColumnMetadata {
    pub name: String,
    pub data_type: String,
    pub nullable: bool,
    pub is_primary_key: bool,
}

/// A declared outgoing constraint with source/target columns in pairing order.
/// A database that doesn't name a target column supplies None; never infer one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErForeignKeyMetadata {
    pub target: ErRelationIdentity,
    pub columns: Vec<String>,
    pub target_columns: Vec<Option<String>>,
}
