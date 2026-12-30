//! The editor must respect each capability independently.

use datazen_ui::structure_editor::{
    is_control_enabled::is_control_enabled, StructureCapabilities, StructureCapabilityFlag,
};

// --- isControlEnabled ------------------------------------------------------

const ALL_FLAGS: [StructureCapabilityFlag; 17] = [
    StructureCapabilityFlag::CreateTable,
    StructureCapabilityFlag::AddColumn,
    StructureCapabilityFlag::DropColumn,
    StructureCapabilityFlag::RenameColumn,
    StructureCapabilityFlag::AlterType,
    StructureCapabilityFlag::AlterNullability,
    StructureCapabilityFlag::AlterDefault,
    StructureCapabilityFlag::AlterPrimaryKey,
    StructureCapabilityFlag::ReorderColumn,
    StructureCapabilityFlag::Comment,
    StructureCapabilityFlag::CreateIndex,
    StructureCapabilityFlag::DropIndex,
    StructureCapabilityFlag::RebuildIndex,
    StructureCapabilityFlag::IndexType,
    StructureCapabilityFlag::IndexInclude,
    StructureCapabilityFlag::IndexFilter,
    StructureCapabilityFlag::IndexComment,
];

/// Test-only setter so each flag can be toggled independently.
fn set_flag(caps: &mut StructureCapabilities, flag: StructureCapabilityFlag, value: bool) {
    match flag {
        StructureCapabilityFlag::CreateTable => caps.create_table = value,
        StructureCapabilityFlag::AddColumn => caps.add_column = value,
        StructureCapabilityFlag::DropColumn => caps.drop_column = value,
        StructureCapabilityFlag::RenameColumn => caps.rename_column = value,
        StructureCapabilityFlag::AlterType => caps.alter_type = value,
        StructureCapabilityFlag::AlterNullability => caps.alter_nullability = value,
        StructureCapabilityFlag::AlterDefault => caps.alter_default = value,
        StructureCapabilityFlag::AlterPrimaryKey => caps.alter_primary_key = value,
        StructureCapabilityFlag::ReorderColumn => caps.reorder_column = value,
        StructureCapabilityFlag::Comment => caps.comment = value,
        StructureCapabilityFlag::CreateIndex => caps.create_index = value,
        StructureCapabilityFlag::DropIndex => caps.drop_index = value,
        StructureCapabilityFlag::RebuildIndex => caps.rebuild_index = value,
        StructureCapabilityFlag::IndexType => caps.index_type = value,
        StructureCapabilityFlag::IndexInclude => caps.index_include = value,
        StructureCapabilityFlag::IndexFilter => caps.index_filter = value,
        StructureCapabilityFlag::IndexComment => caps.index_comment = value,
    }
}

#[test]
fn is_control_enabled_returns_the_exact_boolean_for_every_flag() {
    // React: caps[control] === true. All-off must be false; turning one flag on
    // must enable exactly that flag and no other.
    let off = StructureCapabilities::default();
    for flag in ALL_FLAGS {
        assert!(
            !is_control_enabled(&off, flag),
            "{flag:?}: an absent/false cap must fail closed"
        );
    }

    for on_flag in ALL_FLAGS {
        let mut caps = StructureCapabilities::default();
        set_flag(&mut caps, on_flag, true);
        for flag in ALL_FLAGS {
            assert_eq!(
                is_control_enabled(&caps, flag),
                flag == on_flag,
                "{flag:?} must be {} when only {on_flag:?} is on",
                flag == on_flag
            );
        }
    }
}
