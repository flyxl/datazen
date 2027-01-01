//! Boolean controls of the structure editor. Keep each external identifier
//! with the field it reads. The strategy, dialect and index methods are
//! metadata and cannot be selected as control flags.

pub use datazen_sql::schema::StructureCapabilities;

crate::state_macros::named_enum! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum StructureCapabilityFlag {
        CreateTable => "createTable",
        AddColumn => "addColumn",
        DropColumn => "dropColumn",
        RenameColumn => "renameColumn",
        AlterType => "alterType",
        AlterNullability => "alterNullability",
        AlterDefault => "alterDefault",
        AlterPrimaryKey => "alterPrimaryKey",
        ReorderColumn => "reorderColumn",
        Comment => "comment",
        CreateIndex => "createIndex",
        DropIndex => "dropIndex",
        RebuildIndex => "rebuildIndex",
        IndexType => "indexType",
        IndexInclude => "indexInclude",
        IndexFilter => "indexFilter",
        IndexComment => "indexComment",
    }
    pub fn as_str;
    pub fn from_str;
}

impl StructureCapabilityFlag {
    /// Stable iteration order shared with the extension contract.
    pub const ALL: [Self; 17] = [
        Self::CreateTable,
        Self::AddColumn,
        Self::DropColumn,
        Self::RenameColumn,
        Self::AlterType,
        Self::AlterNullability,
        Self::AlterDefault,
        Self::AlterPrimaryKey,
        Self::ReorderColumn,
        Self::Comment,
        Self::CreateIndex,
        Self::DropIndex,
        Self::RebuildIndex,
        Self::IndexType,
        Self::IndexInclude,
        Self::IndexFilter,
        Self::IndexComment,
    ];
}

pub fn is_control_enabled(caps: &StructureCapabilities, control: StructureCapabilityFlag) -> bool {
    match control {
        StructureCapabilityFlag::CreateTable => caps.create_table,
        StructureCapabilityFlag::AddColumn => caps.add_column,
        StructureCapabilityFlag::DropColumn => caps.drop_column,
        StructureCapabilityFlag::RenameColumn => caps.rename_column,
        StructureCapabilityFlag::AlterType => caps.alter_type,
        StructureCapabilityFlag::AlterNullability => caps.alter_nullability,
        StructureCapabilityFlag::AlterDefault => caps.alter_default,
        StructureCapabilityFlag::AlterPrimaryKey => caps.alter_primary_key,
        StructureCapabilityFlag::ReorderColumn => caps.reorder_column,
        StructureCapabilityFlag::Comment => caps.comment,
        StructureCapabilityFlag::CreateIndex => caps.create_index,
        StructureCapabilityFlag::DropIndex => caps.drop_index,
        StructureCapabilityFlag::RebuildIndex => caps.rebuild_index,
        StructureCapabilityFlag::IndexType => caps.index_type,
        StructureCapabilityFlag::IndexInclude => caps.index_include,
        StructureCapabilityFlag::IndexFilter => caps.index_filter,
        StructureCapabilityFlag::IndexComment => caps.index_comment,
    }
}
