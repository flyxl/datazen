use datazen_ui::views::{
    mapping_gate_allows_advance, mapping_gate_block_reason, TransferColumnMapping, TransferTableVm,
};

fn mapping(source: &str, target: &str, skip: bool) -> TransferColumnMapping {
    TransferColumnMapping {
        source_column: source.to_owned(),
        target_column: target.to_owned(),
        skip,
        target_native_type: None,
    }
}

#[test]
fn mapping_gate_rules() {
    let gate_table = |enabled: bool, create_new: bool, target: &str, mapped: bool| {
        let mut table = TransferTableVm {
            enabled,
            create_new,
            target_table: target.to_owned(),
            ..TransferTableVm::default()
        };
        if mapped {
            table.source_columns = Some(vec!["c".to_owned()]);
            table.column_mappings = vec![mapping("c", "c", false)];
        }
        table
    };
    // An enabled, named, mapped row clears the gate.
    assert!(mapping_gate_allows_advance(&[gate_table(
        true, false, "t", true
    )]));
    // A disabled row cannot (React 69-70).
    assert!(!mapping_gate_allows_advance(&[gate_table(
        false, false, "t", true
    )]));
    // A create-new row behind whitespace is the refused shape (React 72).
    assert!(!mapping_gate_allows_advance(&[gate_table(
        true, true, " ", true
    )]));
    assert!(mapping_gate_allows_advance(&[gate_table(
        true, true, "typed", true
    )]));
    // No active mappings: shut (tableHasActiveMappings, React 58-60).
    assert!(!mapping_gate_allows_advance(&[gate_table(
        true, false, "t", false
    )]));
    // The block reason: only the unnamed create-new case is reported
    // (React 92-100).
    let mut rows = vec![gate_table(true, true, " ", true)];
    assert_eq!(
        mapping_gate_block_reason(&rows),
        Some("transfer.mapping.targetNameRequired")
    );
    // A table-less gate is "still working", not a dead end: no reason.
    rows.clear();
    assert_eq!(mapping_gate_block_reason(&rows), None);
    // An unmapped enabled non-create row reports nothing either.
    assert_eq!(
        mapping_gate_block_reason(&[gate_table(true, false, "t", false)]),
        None
    );
}
