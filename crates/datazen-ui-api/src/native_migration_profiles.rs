//! Stable saved migration settings and revision-bound requests for the native tools.
//! Runtime connection leases, comparison plans, credentials and file targets are
//! owned by their execution ports and never travel through the profile repository.

use crate::native_transfer::{NativeSqlFileCompression, NativeSqlFileEncoding, NativeSqlFileMode};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Transfer,
    Sync,
    Schema,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Revision {
    pub id: String,
    pub updated_at: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Summary {
    pub name: String,
    pub revision: Revision,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Draft {
    pub name: String,
    pub source: Endpoint,
    pub target: Option<Endpoint>,
    pub tables: Vec<Table>,
    pub options: Options,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Endpoint {
    pub connection_id: String,
    pub database: Option<String>,
    pub schema: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Table {
    pub source_table: String,
    pub target_table: String,
    pub enabled: bool,
    pub create_new: bool,
    pub columns: Vec<(String, String)>,
    pub target_type_overrides: Vec<crate::native_database_transfer::TargetTypeOverride>,
    pub ddl_override: Option<String>,
    pub source_selection: crate::native_transfer_scope::SourceSelection,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Options {
    Transfer(TransferOptions),
    Sync(SyncOptions),
    Schema(SchemaOptions),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SchemaOptions {
    pub allow_destructive: bool,
    pub include_indexes: bool,
    pub require_rollback: bool,
    pub target_only_tables: Vec<String>,
    pub source_objects: Vec<crate::native_schema_deploy::SchemaObject>,
    pub target_objects: Vec<crate::native_schema_deploy::SchemaObject>,
}

impl Default for SchemaOptions {
    fn default() -> Self {
        Self {
            allow_destructive: false,
            include_indexes: true,
            require_rollback: false,
            target_only_tables: Vec::new(),
            source_objects: Vec::new(),
            target_objects: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum TransferDestination {
    #[default]
    Database,
    SqlFile {
        dialect: Option<String>,
        encoding: NativeSqlFileEncoding,
        compression: NativeSqlFileCompression,
        database: Option<String>,
        schema: Option<String>,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TransferWriteMode {
    #[default]
    Insert,
    TruncateInsert,
    DropCreateInsert,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransferOptions {
    pub destination: TransferDestination,
    pub mode: NativeSqlFileMode,
    pub write_mode: TransferWriteMode,
    pub batch_size: u32,
    pub stop_on_error: bool,
    pub confirmed_destructive: bool,
    pub use_target_default_collation: bool,
}

impl Default for TransferOptions {
    fn default() -> Self {
        Self {
            destination: TransferDestination::Database,
            mode: NativeSqlFileMode::Data,
            write_mode: TransferWriteMode::Insert,
            batch_size: 500,
            stop_on_error: true,
            confirmed_destructive: false,
            use_target_default_collation: false,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SyncConflictPolicy {
    #[default]
    Abort,
    Skip,
    Force,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SyncLargeValueMode {
    #[default]
    Full,
    Hash,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SyncMatchingStrategy {
    #[default]
    PrimaryKey,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SyncOptions {
    pub insert: bool,
    pub update: bool,
    pub delete: bool,
    pub matching_strategy: SyncMatchingStrategy,
    pub batch_size: u32,
    pub large_value_mode: SyncLargeValueMode,
    pub conflict_policy: SyncConflictPolicy,
}

impl Default for SyncOptions {
    fn default() -> Self {
        Self {
            insert: true,
            update: true,
            delete: false,
            matching_strategy: SyncMatchingStrategy::PrimaryKey,
            batch_size: 1000,
            large_value_mode: SyncLargeValueMode::Full,
            conflict_policy: SyncConflictPolicy::Abort,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    List,
    Load(Revision),
    Save {
        expected: Option<Revision>,
        draft: Draft,
    },
    Delete(Revision),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reply {
    List(Vec<Summary>),
    Loaded {
        profile: Summary,
        draft: Draft,
    },
    Saved {
        profile: Summary,
        list: Vec<Summary>,
    },
    Deleted(Vec<Summary>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Unavailable,
    Unreadable,
    Unwritable,
    Stale,
    MissingConnection,
    Invalid,
    UnsupportedScope,
}

impl Error {
    pub fn message(self) -> &'static str {
        match self {
            Self::Unavailable => "Migration profiles are unavailable.",
            Self::Unreadable => "Could not read the saved migration profiles.",
            Self::Unwritable => "Could not update the saved migration profiles.",
            Self::Stale => {
                "This profile changed or was removed. Reload the saved profiles and try again."
            }
            Self::MissingConnection => "A connection used by this profile is no longer available.",
            Self::Invalid => "Enter a profile name and select the required endpoints.",
            Self::UnsupportedScope => {
                "This profile contains a scope that this window cannot restore."
            }
        }
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.message())
    }
}

impl std::error::Error for Error {}
