//! Drafts, capabilities and change plans for the structure editor.
//! The native create-table path supplies the resolved database and schema.

pub mod build_structure_change_request;
pub mod control_hints;
// T085: the remaining pure `.ts` helpers (draft IDs/defaults + DDL warnings).
pub mod draft_defaults;
pub mod draft_ids;
// T124: the capability/schema helpers from `lib/structureEditor`.
pub mod is_control_enabled;
// T156: contract verification + gap-fill for React lib/structureEditor/types.ts.
pub mod types;

pub use datazen_sql::schema::{StructureChangeMode, StructureColumnDraft};

/// Mirror of `StructureIndexDraft`.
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

/// Mirror of the value returned by `buildStructureChangeRequest`. Both
/// `original*` arrays are always present — create mode stores empty vectors,
/// which is what the React object literal does.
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

/// The three possible values of `DatabaseTypeMeta.connectionView`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectionView {
    Sql,
    Keyvalue,
    Document,
}

/// The subset of `StructureEditorUiConfig` the ported helpers inspect.
/// `enabled` is optional in React (`enabled?: boolean`); absent stays `None`.
/// `default_column_type` is required in React (`defaultColumnType: string`) and
/// is what `draftDefaults.defaultCreateColumns` seeds both drafts with.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StructureEditorUiConfig {
    pub enabled: Option<bool>,
    pub default_column_type: String,
}

pub use datazen_sql::schema::{PlanStatement, StatementRisk, StructureChangePlan};

/// The subset of `DatabaseTypeMeta` read by `canOpenStructureEditor`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DatabaseTypeMeta {
    pub is_key_value: bool,
    pub connection_view: ConnectionView,
    pub structure_editor: Option<StructureEditorUiConfig>,
    pub supports_sql: bool,
}

pub use datazen_sql::schema::AlterStrategy;
pub use is_control_enabled::{StructureCapabilities, StructureCapabilityFlag};
