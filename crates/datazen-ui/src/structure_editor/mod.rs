//! Drafts, capabilities and change plans for the structure editor.
//! The native create-table path supplies the resolved database and schema.

pub mod build_structure_change_request;
pub mod can_open_structure_editor;
pub mod control_hints;
// T085: the remaining pure `.ts` helpers (draft IDs/defaults + DDL warnings).
pub mod ddl_apply_warnings;
pub mod draft_defaults;
pub mod draft_ids;
// T124: the capability/schema helpers from `lib/structureEditor`.
pub mod is_control_enabled;
// T156: contract verification + gap-fill for React lib/structureEditor/types.ts.
pub mod types;

crate::state_macros::named_enum! {
    #[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
    pub enum StructureChangeMode {
        #[default]
        Create => "create",
        Alter => "alter",
    }
    pub fn as_str;
    pub fn from_str;
}

impl StructureChangeMode {
    pub const ALL: [Self; 2] = [Self::Create, Self::Alter];
}

/// Mirror of `StructureColumnDraft`. Fields are public to the crate so the
/// ported transformation and its tests can construct drafts verbatim.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StructureColumnDraft {
    pub id: String,
    pub name: String,
    pub data_type: String,
    pub nullable: bool,
    pub default_value: Option<String>,
    pub comment: Option<String>,
    pub is_primary_key: bool,
    pub is_auto_increment: bool,
    pub is_unique: bool,
}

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

crate::state_macros::named_enum! {
    /// Mirror of `StatementRisk` (`'additive' | 'destructive' | 'rewrite'`).
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum StatementRisk {
        Additive => "additive",
        Destructive => "destructive",
        Rewrite => "rewrite",
    }
    /// The exact React string literal for this risk, used when the DDL warning
    /// joins the de-duplicated risky statement labels.
    pub fn as_str;
    pub fn from_str;
}

impl StatementRisk {
    /// Schema comparison and table editing use the same risk vocabulary.
    pub fn wire_str(self) -> &'static str {
        self.as_str()
    }

    pub fn from_wire_str(value: &str) -> Option<Self> {
        Self::from_str(value)
    }

    /// The two risks `ddlApplyWarnings` treats as requiring confirmation.
    pub fn is_risky(self) -> bool {
        matches!(self, StatementRisk::Destructive | StatementRisk::Rewrite)
    }
}

/// Mirror of `PlanStatement` (`{ sql, summary, risk }`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanStatement {
    pub sql: String,
    pub summary: String,
    pub risk: StatementRisk,
}

/// Mirror of `StructureChangePlan` (`{ statements, warnings? }`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StructureChangePlan {
    pub statements: Vec<PlanStatement>,
    pub warnings: Option<Vec<String>>,
}

/// The subset of `DatabaseTypeMeta` read by `canOpenStructureEditor`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DatabaseTypeMeta {
    pub is_key_value: bool,
    pub connection_view: ConnectionView,
    pub structure_editor: Option<StructureEditorUiConfig>,
    pub supports_sql: bool,
}

crate::state_macros::named_enum! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
    pub enum AlterStrategy {
        #[default]
        None => "none",
        Direct => "direct",
        SqliteRebuild => "sqliteRebuild",
    }
    pub fn as_str;
    pub fn from_str;
}

impl AlterStrategy {
    pub const ALL: [Self; 3] = [Self::None, Self::Direct, Self::SqliteRebuild];
}

pub use is_control_enabled::{StructureCapabilities, StructureCapabilityFlag};
