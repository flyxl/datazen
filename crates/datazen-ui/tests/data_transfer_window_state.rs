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
    assert!(mapping_gate_allows_advance(&[gate_table(
        true, false, "t", true
    )]));
    assert!(!mapping_gate_allows_advance(&[gate_table(
        false, false, "t", true
    )]));
    assert!(!mapping_gate_allows_advance(&[gate_table(
        true, true, " ", true
    )]));
    assert!(mapping_gate_allows_advance(&[gate_table(
        true, true, "typed", true
    )]));
    assert!(!mapping_gate_allows_advance(&[gate_table(
        true, false, "t", false
    )]));
    let mut rows = vec![gate_table(true, true, " ", true)];
    assert_eq!(
        mapping_gate_block_reason(&rows),
        Some("transfer.mapping.targetNameRequired")
    );
    rows.clear();
    assert_eq!(mapping_gate_block_reason(&rows), None);
    assert_eq!(
        mapping_gate_block_reason(&[gate_table(true, false, "t", false)]),
        None
    );
}
