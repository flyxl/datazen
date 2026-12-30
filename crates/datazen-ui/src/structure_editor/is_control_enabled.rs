//! Boolean controls of the structure editor. Keep each external identifier
//! with the field it reads. The strategy, dialect and index methods are
//! metadata and cannot be selected as control flags.

use super::AlterStrategy;

macro_rules! controls {
    ($($flag:ident => $field:ident: $key:literal,)+) => {
        #[derive(Debug, Clone, PartialEq, Eq, Default)]
        pub struct StructureCapabilities {
            $(pub $field: bool,)+
            pub alter_strategy: AlterStrategy,
            pub dialect_id: String,
            pub index_methods: Vec<String>,
        }

        crate::state_macros::named_enum! {
            #[derive(Debug, Clone, Copy, PartialEq, Eq)]
            pub enum StructureCapabilityFlag {
                $($flag => $key,)+
            }
            pub fn as_str;
            pub fn from_str;
        }

        impl StructureCapabilityFlag {
            /// Stable iteration order shared with the extension contract.
            pub const ALL: [Self; 17] = [$(Self::$flag,)+];
        }

        pub fn is_control_enabled(caps: &StructureCapabilities, control: StructureCapabilityFlag) -> bool {
            match control {
                $(StructureCapabilityFlag::$flag => caps.$field,)+
            }
        }
    };
}

controls! {
    CreateTable => create_table: "createTable",
    AddColumn => add_column: "addColumn",
    DropColumn => drop_column: "dropColumn",
    RenameColumn => rename_column: "renameColumn",
    AlterType => alter_type: "alterType",
    AlterNullability => alter_nullability: "alterNullability",
    AlterDefault => alter_default: "alterDefault",
    AlterPrimaryKey => alter_primary_key: "alterPrimaryKey",
    ReorderColumn => reorder_column: "reorderColumn",
    Comment => comment: "comment",
    CreateIndex => create_index: "createIndex",
    DropIndex => drop_index: "dropIndex",
    RebuildIndex => rebuild_index: "rebuildIndex",
    IndexType => index_type: "indexType",
    IndexInclude => index_include: "indexInclude",
    IndexFilter => index_filter: "indexFilter",
    IndexComment => index_comment: "indexComment",
}
