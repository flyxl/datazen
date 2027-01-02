
pub mod build_structure_change_request;
pub mod control_hints;
pub mod draft_defaults;
pub mod draft_ids;
pub mod is_control_enabled;
pub mod types;

pub use datazen_sql::schema::{StructureChangeMode, StructureColumnDraft};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StructureIndexDraft {
    pub id: String,
    pub name: String,
    pub columns: Vec<String>,
    pub is_unique: bool,
    pub is_primary: bool,
    pub index_type: Option<String>,
    pub include_columns: Option<Vec<String>>,
    pub filter: Option<String>,
    pub comment: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StructureChangeRequest {
    pub mode: StructureChangeMode,
    pub table: String,
    pub schema: Option<String>,
    pub original_columns: Vec<StructureColumnDraft>,
    pub current_columns: Vec<StructureColumnDraft>,
    pub original_indexes: Vec<StructureIndexDraft>,
    pub current_indexes: Vec<StructureIndexDraft>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectionView {
    Sql,
    Keyvalue,
    Document,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StructureEditorUiConfig {
    pub enabled: Option<bool>,
    pub default_column_type: String,
}

pub use datazen_sql::schema::{PlanStatement, StatementRisk, StructureChangePlan};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DatabaseTypeMeta {
    pub is_key_value: bool,
    pub connection_view: ConnectionView,
    pub structure_editor: Option<StructureEditorUiConfig>,
    pub supports_sql: bool,
}

pub use datazen_sql::schema::AlterStrategy;
pub use is_control_enabled::{StructureCapabilities, StructureCapabilityFlag};
