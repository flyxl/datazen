
use datazen_ui::views::{
    auto_match_column_mappings, clear_unmapped_column_mappings, mapping_gate_allows_advance,
    mapping_gate_block_reason, normalize_column_mappings, unmapped_target_columns,
    TransferColumnMapping, TransferMappingStatus, TransferTableVm,
};

fn mapping(source: &str, target: &str, skip: bool) -> TransferColumnMapping {
    TransferColumnMapping {
        source_column: source.to_owned(),
        target_column: target.to_owned(),
        skip,
        target_native_type: None,
    }
}

fn table(mappings: &[TransferColumnMapping]) -> TransferTableVm {
    TransferTableVm {
        source_table: "users".to_owned(),
        target_table: "users".to_owned(),
        status: TransferMappingStatus::Matched,
        create_new: false,
        enabled: true,
        column_mappings: mappings.to_vec(),
        source_columns: None,
        target_columns: None,
        source_column_types: Vec::new(),
        source_primary_keys: None,
        recordset: None,
    }
}

#[test]
fn the_normalize_interplay_of_list_and_repeats() {
    let t = table(&[mapping("b", "x", false), mapping("a", "y", false), mapping("b", "z", false)]);
    let normalized = normalize_column_mappings(&t);
    assert_eq!(
        normalized.iter().map(|m| m.source_column.as_str()).collect::<Vec<_>>(),
        vec!["b", "a"]
    );
    assert_eq!(normalized[0].target_column, "z");
    assert!(!normalized[0].skip);
    assert_eq!(normalized[1].target_column, "y");

    let t = table(&[mapping("a", "y", false), mapping("zz", "q", false)]);
    let mut with_list = t.clone();
    with_list.source_columns = Some(vec!["a".to_owned()]);
    let normalized = normalize_column_mappings(&with_list);
    assert_eq!(normalized.len(), 1, "the listed set is the row set");
    assert_eq!(normalized[0].source_column, "a");
}

#[test]
fn the_auto_match_then_clear_round_trip() {
    let sources = vec!["id".to_owned(), "name".to_owned()];
    let targets = vec!["id".to_owned()];
    let existing = vec![mapping("name", "display_name", false)];
    let matched = auto_match_column_mappings(&sources, &targets, &existing);
    assert_eq!(matched[1].target_column, "");
    assert!(matched[1].skip);
    let cleared = clear_unmapped_column_mappings(&matched);
    assert_eq!(cleared[1].target_column, "");
    assert!(cleared[1].skip);
    assert_eq!(cleared[0].target_column, "id");
    assert!(!cleared[0].skip);

    let manual = vec![mapping("a", "custom_target", false)];
    let cleared = clear_unmapped_column_mappings(&manual);
    assert_eq!(cleared[0].target_column, "custom_target");
    assert!(!cleared[0].skip);
}

#[test]
fn the_unmapped_targets_skipped_and_empty_distinction() {
    let t = table(&[mapping("a", "ta", false), mapping("b", "tb", true), mapping("c", "", false)]);
    let mut with_targets = t.clone();
    with_targets.target_columns =
        Some(vec!["ta".to_owned(), "tb".to_owned(), "tc".to_owned()]);
    assert_eq!(
        unmapped_target_columns(&with_targets),
        vec!["tb".to_owned(), "tc".to_owned()],
        "the skipped row's target and the unreferenced one, in target order"
    );

    let t = table(&[mapping("a", "", false)]);
    let mut with_targets = t.clone();
    with_targets.target_columns = Some(vec!["ta".to_owned()]);
    assert_eq!(unmapped_target_columns(&with_targets), vec!["ta".to_owned()]);
}

#[test]
fn the_gate_pairs_mixed_rows_matrix() {
    let mut unnamed = table(&[mapping("a", "ta", false)]);
    unnamed.create_new = true;
    unnamed.target_table = String::new();
    let clearing = table(&[mapping("b", "tb", false)]);
    assert!(mapping_gate_allows_advance(&[unnamed.clone(), clearing.clone()]));
    assert_eq!(mapping_gate_block_reason(&[unnamed.clone(), clearing]), None);

    assert_eq!(
        mapping_gate_block_reason(&[unnamed.clone()]),
        Some("transfer.mapping.targetNameRequired")
    );

    let mut named = table(&[mapping("a", "ta", false)]);
    named.create_new = true;
    named.target_table = "fresh".to_owned();
    assert!(mapping_gate_allows_advance(&[named]));

    let mut empty_named = table(&[mapping("a", "", true)]);
    empty_named.create_new = true;
    empty_named.target_table = String::new();
    assert_eq!(mapping_gate_block_reason(&[empty_named]), None);
}
