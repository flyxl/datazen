
use crate::{native_navigator_objects, NativeStructureTarget};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForeignKeySpec {
    pub name: String,
    pub columns: Vec<String>,
    pub target_table: String,
    pub target_columns: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeForeignKeyActionsRequest {
    pub generation: u32,
    pub attachment: native_navigator_objects::Attachment,
    pub target: NativeStructureTarget,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeForeignKeyActions {
    pub key: ForeignKeySpec,
    pub on_update: Option<String>,
    pub on_delete: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InboundRef {
    pub table: String,
    pub column: String,
    pub referenced_column: String,
    pub constraint: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IndexSpec {
    pub name: String,
    pub columns: Vec<String>,
    pub unique: bool,
    pub index_type: Option<String>,
    pub primary: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NativeIndexChange {
    Create {
        name: String,
        columns: Vec<String>,
        unique: bool,
        method: String,
    },
    Drop {
        name: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeReviewedIndexPlan {
    pub target: NativeStructureTarget,
    pub revision: u64,
    pub change: NativeIndexChange,
    pub proof: String,
    pub plan: datazen_sql::schema::StructureChangePlan,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeIndexReview {
    pub capabilities: datazen_sql::schema::StructureCapabilities,
    pub reviewed: Option<NativeReviewedIndexPlan>,
}

pub type NativeIndexReviewReply = std::sync::mpsc::Receiver<Result<NativeIndexReview, String>>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ColumnDraft {
    AddColumn { name: String, sql_type: String },
    ChangeType { column: String, sql_type: String },
}

impl ColumnDraft {
    pub fn sql(&self, table: &str) -> String {
        match self {
            Self::AddColumn { name, sql_type } => {
                format!("ALTER TABLE {table} ADD COLUMN {name} {sql_type};")
            }
            Self::ChangeType { column, sql_type } => {
                format!("ALTER TABLE {table} ALTER COLUMN {column} TYPE {sql_type};")
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ColumnSpec {
    pub name: String,
    pub sql_type: String,
    pub nullable: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StructureColumnDetail {
    pub name: String,
    pub default_value: Option<String>,
    pub comment: Option<String>,
    pub auto_increment: bool,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct TableStructure {
    pub ddl: String,
    pub columns: Vec<ColumnSpec>,
    pub column_details: Vec<StructureColumnDetail>,
    pub column_error: Option<String>,
    pub primary_keys: Vec<String>,
    pub indexes: Vec<IndexSpec>,
    pub primary_index_names: Vec<String>,
    pub foreign_keys: Vec<ForeignKeySpec>,
}
