use super::*;
use datazen_driver_api::MigrationRisk;

#[test]
fn statement_risk_preserves_public_order_and_wire() {
    for (risk, ordinal, wire) in [
        (StatementRisk::Additive, 0, "\"additive\""),
        (StatementRisk::Destructive, 1, "\"destructive\""),
        (StatementRisk::Rewrite, 2, "\"rewrite\""),
    ] {
        let shared: datazen_driver_api::StatementRisk = risk;
        assert_eq!(shared as u8, ordinal);
        assert_eq!(serde_json::to_string(&risk).unwrap(), wire);
        assert_eq!(serde_json::from_str::<StatementRisk>(wire).unwrap(), risk);
    }
    assert!(serde_json::from_str::<StatementRisk>("\"unknown\"").is_err());
}

#[test]
fn explicit_renderer_mapping_preserves_both_discriminant_contracts() {
    for (risk, ordinal, expected) in [
        (MigrationRisk::Additive, 0, StatementRisk::Additive),
        (MigrationRisk::Rewrite, 1, StatementRisk::Rewrite),
        (MigrationRisk::Destructive, 2, StatementRisk::Destructive),
    ] {
        assert_eq!(risk as u8, ordinal);
        assert_eq!(rendered_risk(risk), expected);
    }
}
