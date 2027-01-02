use super::*;

#[test]
fn page_summary_preserves_exact_legacy_icon_omission_and_null_decode() {
    for input in [
        r#"{"id":"notes","title":"页面"}"#,
        r#"{"id":"notes","title":"页面","icon":null}"#,
    ] {
        let parsed: WappPageSummary = serde_json::from_str(input).unwrap();
        assert_eq!(parsed.icon, None);
        assert_eq!(
            serde_json::to_string(&parsed).unwrap(),
            r#"{"id":"notes","title":"页面"}"#
        );
    }
    let input = r#"{"id":"notes","title":"","icon":""}"#;
    assert_eq!(
        serde_json::to_string(&serde_json::from_str::<WappPageSummary>(input).unwrap()).unwrap(),
        input
    );
    assert!(serde_json::from_str::<WappPageSummary>(r#"{"id":"notes"}"#).is_err());
    assert!(serde_json::from_str::<WappPageSummary>(
        r#"{"id":"notes","title":"页面","icon":1}"#
    )
    .is_err());
}

#[test]
fn theme_summary_preserves_required_modes_and_order() {
    for input in [
        r#"{"id":"lunar","name":"月亮","modes":["dark","light","dark"]}"#,
        r#"{"id":"lunar","name":"","modes":[]}"#,
    ] {
        assert_eq!(
            serde_json::to_string(&serde_json::from_str::<WappThemeSummary>(input).unwrap()).unwrap(),
            input
        );
    }
    assert!(serde_json::from_str::<WappThemeSummary>(r#"{"id":"lunar","name":"月亮"}"#).is_err());
    assert!(serde_json::from_str::<WappThemeSummary>(
        r#"{"id":"lunar","name":"月亮","modes":null}"#
    )
    .is_err());
}
