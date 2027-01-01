use super::{NativeSqlFileMode, NativeSqlFileWriteMode};
use crate::native_migration_profiles::TransferWriteMode;

#[test]
fn transfer_modes_keep_existing_wire_and_default() {
    use NativeSqlFileMode::*;
    for (mode, json) in [
        (Structure, "\"structure\""),
        (Data, "\"data\""),
        (StructureAndData, "\"structureAndData\""),
    ] {
        assert_eq!(serde_json::to_string(&mode).unwrap(), json);
        assert_eq!(
            serde_json::from_str::<NativeSqlFileMode>(json).unwrap(),
            mode
        );
    }
    assert_eq!(NativeSqlFileMode::default(), Data);
    for invalid in [
        "\"Data\"",
        "\"structure_and_data\"",
        "\"unknown\"",
        "null",
        "1",
    ] {
        assert!(serde_json::from_str::<NativeSqlFileMode>(invalid).is_err());
    }
}

#[test]
fn transfer_write_modes_share_type_and_keep_core_wire_and_destructive_rule() {
    use NativeSqlFileWriteMode::*;
    for (mode, json, destructive) in [
        (Insert, "\"insert\"", false),
        (TruncateInsert, "\"truncateInsert\"", true),
        (DropCreateInsert, "\"dropCreateInsert\"", true),
    ] {
        let profile: TransferWriteMode = mode;
        assert_eq!(profile, mode);
        assert_eq!(profile.is_destructive(), destructive);
        assert_eq!(serde_json::to_string(&mode).unwrap(), json);
        assert_eq!(
            serde_json::from_str::<TransferWriteMode>(json).unwrap(),
            mode
        );
    }
    assert_eq!(TransferWriteMode::default(), Insert);
    assert_eq!(NativeSqlFileWriteMode::default(), Insert);
    for invalid in [
        "\"Insert\"",
        "\"truncate_insert\"",
        "\"unknown\"",
        "null",
        "1",
    ] {
        assert!(serde_json::from_str::<NativeSqlFileWriteMode>(invalid).is_err());
    }
}

#[test]
fn migration_limitations_keep_the_existing_public_persistence_keys() {
    assert_eq!(
        crate::SCHEMA_DIFF_LIMITATIONS_DISMISSED_KEY,
        "datazen:schema-diff-limitations-dismissed"
    );
    assert_eq!(
        crate::TRANSFER_LIMITATIONS_DISMISSED_KEY,
        "datazen:transfer-limitations-dismissed"
    );
    assert_ne!(
        crate::SCHEMA_DIFF_LIMITATIONS_DISMISSED_KEY,
        crate::TRANSFER_LIMITATIONS_DISMISSED_KEY
    );
}
