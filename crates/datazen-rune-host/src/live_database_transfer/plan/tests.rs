use super::*;
use datazen_ui_api::{
    native_migration_profiles::TransferWriteMode,
    native_transfer::{NativeSqlFileMode, NativeSqlFileWriteMode},
};

#[test]
fn transfer_public_mode_paths_preserve_one_value_type_and_wire() {
    let mode: NativeSqlFileMode = TransferMode::StructureAndData;
    let core: datazen::migration::data_transfer::model::TransferMode = mode;
    assert_eq!(
        serde_json::to_string(&core).unwrap(),
        "\"structureAndData\""
    );
    let mode: NativeSqlFileWriteMode = WriteMode::DropCreateInsert;
    let profile: TransferWriteMode = mode;
    let core: datazen::migration::data_transfer::model::WriteMode = profile;
    assert_eq!(
        serde_json::to_string(&core).unwrap(),
        "\"dropCreateInsert\""
    );
    assert!(core.is_destructive());
}

#[test]
fn database_mode_rules_keep_all_nine_requested_combinations() {
    use TransferMode::*;
    use WriteMode::*;
    let refused = Err("Choose Insert for a structure-only transfer.");
    for (mode, write, want) in [
        (Structure, Insert, Ok(Structure)),
        (Structure, TruncateInsert, refused),
        (Structure, DropCreateInsert, refused),
        (Data, Insert, Ok(Data)),
        (Data, TruncateInsert, Ok(Data)),
        (Data, DropCreateInsert, Ok(StructureAndData)),
        (StructureAndData, Insert, Ok(StructureAndData)),
        (StructureAndData, TruncateInsert, Ok(StructureAndData)),
        (StructureAndData, DropCreateInsert, Ok(StructureAndData)),
    ] {
        assert_eq!(effective_database_mode(mode, write), want);
    }
}
