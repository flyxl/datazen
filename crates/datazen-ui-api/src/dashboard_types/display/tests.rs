use super::*;

#[test]
fn picker_fallbacks_do_not_relax_persisted_values() {
    for mode in [
        RefreshMode::Manual,
        RefreshMode::OnOpen,
        RefreshMode::Interval,
    ] {
        assert_eq!(RefreshMode::from_str(mode.as_str()), mode);
    }
    for mode in [ViewMode::Chart, ViewMode::Table] {
        assert_eq!(ViewMode::from_str(mode.as_str()), mode);
    }
    assert_eq!(RefreshPolicy::default(), DEFAULT_REFRESH);
    assert_eq!(RefreshMode::default(), RefreshMode::Manual);
    assert_eq!(RefreshMode::from_str("onopen"), RefreshMode::Manual);
    assert_eq!(ViewMode::from_str("TABLE"), ViewMode::Chart);
    assert!(serde_json::from_str::<RefreshMode>(r#""onopen""#).is_err());
    assert!(serde_json::from_str::<ViewMode>(r#""TABLE""#).is_err());
}
