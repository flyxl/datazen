use datazen_ui::table_data_connection_state::{CountStrategy, FilterCondition, FilterLogic};
use serde_json::json;

#[test]
fn audit_mirror_all_enum_variants_present() {
    // Every variant the React unions declare must exist on the Rust side.
    let counts = [
        CountStrategy::Exact,
        CountStrategy::Estimated,
        CountStrategy::Unsupported,
    ];
    assert_eq!(counts.len(), 3);
    assert_ne!(counts[0], counts[1]);
    assert_ne!(counts[1], counts[2]);

    assert_ne!(FilterLogic::And, FilterLogic::Or);
    assert_eq!(FilterLogic::default(), FilterLogic::And);
    let predicate: datazen_ui_api::native_transfer_scope::Predicate =
        serde_json::from_value(json!({})).unwrap();
    assert_eq!(predicate.logic, FilterLogic::And);
}

#[test]
fn transfer_drafts_keep_raw_operators_and_share_connectors_with_the_editor() {
    use datazen_ui::components::filter::{FilterConnector, FilterLogic as ViewLogic};
    let condition = FilterCondition {
        column: "age".to_owned(),
        operator: "between".to_owned(),
        value: Some(json!([18, 65])),
        connector: Some(FilterLogic::Or),
    };
    assert_eq!(condition.value, Some(json!([18, 65])));
    assert_eq!(condition.connector, Some(FilterConnector::Or));
    assert_eq!(condition.connector, Some(ViewLogic::Or));
    assert_eq!(
        condition.connector,
        Some(datazen_ui_api::FilterExpressionLogic::Or)
    );
    assert_eq!(
        serde_json::to_value(condition.connector).unwrap(),
        json!("or")
    );
    let unknown = FilterCondition {
        operator: "custom".to_owned(),
        ..condition
    };
    assert_eq!(unknown.operator, "custom");
}
